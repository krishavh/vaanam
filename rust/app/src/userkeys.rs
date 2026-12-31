// User keys: the pure part. No GTK, no files, no globals.
// Parses the user's key overrides, checks them, and resolves the final key table.

use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
    pub name: String,
    pub ch: Option<char>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub prefix: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub keys: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub place: String,
    pub text: String,
    pub wrong: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Text(String),
    Send(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    pub n: usize,
    pub keys: Vec<Key>,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    Action {
        id: String,
        index: usize,
        digit: Option<usize>,
        prefix: bool,
    },
    Own(usize),
}

#[derive(Debug, Clone, Default)]
pub struct Keys {
    pub prefix: Option<Key>,
    pub actions: Vec<(String, Vec<Key>)>,
    pub changed: BTreeSet<String>,
    pub mine: BTreeSet<String>,
    pub own: Vec<Own>,
    pub problems: Vec<Problem>,
    pub mac: bool,
    defaults: Vec<(String, Vec<Key>)>,
}

fn lower_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn is_mouse(name: &str) -> bool {
    matches!(
        name,
        "click" | "middleclick" | "rightclick" | "button8" | "button9"
    )
}

fn is_fkey(name: &str) -> bool {
    if !name.starts_with('f') || name.len() < 2 {
        return false;
    }
    let n = &name[1..];
    if !n.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    match n.parse::<u32>() {
        Ok(v) => (1..=24).contains(&v),
        Err(_) => false,
    }
}

fn is_digit_1_9(name: &str) -> bool {
    let mut it = name.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => ('1'..='9').contains(&c),
        _ => false,
    }
}

fn is_single_char(name: &str) -> bool {
    let mut it = name.chars();
    match (it.next(), it.next()) {
        (Some(_), None) => true,
        _ => false,
    }
}

fn is_letter_or_digit(c: char) -> bool {
    c.is_alphanumeric()
}

fn canonical_named(name: &str) -> Option<&'static str> {
    match name {
        "tab" => Some("tab"),
        "right" => Some("right"),
        "left" => Some("left"),
        "up" => Some("up"),
        "down" => Some("down"),
        "home" => Some("home"),
        "end" => Some("end"),
        "pageup" => Some("pageup"),
        "pagedown" => Some("pagedown"),
        "insert" => Some("insert"),
        "delete" => Some("delete"),
        "backspace" => Some("backspace"),
        "space" => Some("space"),
        "enter" => Some("enter"),
        "esc" => Some("esc"),
        "click" => Some("click"),
        "middleclick" => Some("middleclick"),
        "rightclick" => Some("rightclick"),
        "button8" => Some("button8"),
        "button9" => Some("button9"),
        "1..9" => Some("1..9"),
        _ => None,
    }
}

fn alias_key(name: &str) -> Option<&'static str> {
    match name {
        "escape" => Some("esc"),
        "return" => Some("enter"),
        "del" => Some("delete"),
        "ins" => Some("insert"),
        "pgup" => Some("pageup"),
        "pgdn" => Some("pagedown"),
        "page_up" => Some("pageup"),
        "page_down" => Some("pagedown"),
        "plus" => Some("+"),
        "minus" => Some("-"),
        "comma" => Some(","),
        "period" => Some("."),
        "slash" => Some("/"),
        "backslash" => Some("\\"),
        "equal" => Some("="),
        "grave" => Some("`"),
        "middle-click" => Some("middleclick"),
        "right-click" => Some("rightclick"),
        "back" => Some("button8"),
        "forward" => Some("button9"),
        _ => None,
    }
}

fn is_modifier(name: &str) -> bool {
    matches!(
        name,
        "ctrl"
            | "control"
            | "shift"
            | "alt"
            | "option"
            | "opt"
            | "cmd"
            | "command"
            | "super"
            | "meta"
            | "win"
    )
}

fn apply_modifier(key: &mut Key, name: &str) {
    match name {
        "ctrl" | "control" => key.ctrl = true,
        "shift" => key.shift = true,
        "alt" | "option" | "opt" => key.alt = true,
        "cmd" | "command" | "super" | "meta" | "win" => key.cmd = true,
        _ => {}
    }
}

pub fn key_name(gdk_name: &str, ch: Option<char>, shift: bool) -> String {
    let named = match gdk_name {
        "Return" | "KP_Enter" => Some("enter"),
        "Escape" => Some("esc"),
        "BackSpace" => Some("backspace"),
        "Delete" | "KP_Delete" => Some("delete"),
        "Insert" | "KP_Insert" => Some("insert"),
        "Home" | "KP_Home" => Some("home"),
        "End" | "KP_End" => Some("end"),
        "Page_Up" | "KP_Page_Up" | "Prior" => Some("pageup"),
        "Page_Down" | "KP_Page_Down" | "Next" => Some("pagedown"),
        "Tab" | "ISO_Left_Tab" | "KP_Tab" => Some("tab"),
        "Left" | "KP_Left" => Some("left"),
        "Right" | "KP_Right" => Some("right"),
        "Up" | "KP_Up" => Some("up"),
        "Down" | "KP_Down" => Some("down"),
        "space" | "KP_Space" => Some("space"),
        _ => None,
    };
    if let Some(n) = named {
        return n.to_string();
    }
    if gdk_name.len() >= 2 && gdk_name.starts_with('F') {
        let rest = &gdk_name[1..];
        if rest.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(v) = rest.parse::<u32>() {
                if (1..=24).contains(&v) {
                    return format!("f{}", v);
                }
            }
        }
    }
    if let Some(c) = ch {
        if !c.is_control() {
            let folded = match c {
                '?' => Some('/'),
                '<' => Some(','),
                '>' => Some('.'),
                '=' => Some('+'),
                '_' => Some('-'),
                '{' if shift => Some('['),
                '}' if shift => Some(']'),
                _ => None,
            };
            if let Some(f) = folded {
                return f.to_string();
            }
            if c == ' ' {
                return "space".to_string();
            }
            return lower_char(c).to_string();
        }
    }
    gdk_name.to_lowercase()
}

pub fn parse_key(text: &str) -> Result<Key, String> {
    let mut rest = text.trim();
    if rest.is_empty() {
        return Err("a key is missing".to_string());
    }
    let mut prefix = false;
    let lower = rest.to_ascii_lowercase();
    if lower == "prefix" {
        return Err("a key is missing after Prefix".to_string());
    }
    if lower.starts_with("prefix") {
        let after = &rest[6..];
        if after.chars().next().map(|c| c.is_whitespace()).unwrap_or(false) {
            prefix = true;
            rest = after.trim_start();
            if rest.is_empty() {
                return Err("a key is missing after Prefix".to_string());
            }
        }
    }
    let mut key = Key {
        prefix,
        ctrl: false,
        shift: false,
        alt: false,
        cmd: false,
        key: String::new(),
    };
    loop {
        let mut parts = rest.splitn(2, '+');
        let first = match parts.next() {
            Some(v) => v,
            None => break,
        };
        let second = parts.next();
        if let Some(after) = second {
            let m = first.to_ascii_lowercase();
            if is_modifier(&m) {
                apply_modifier(&mut key, &m);
                rest = after;
                continue;
            }
        }
        break;
    }
    if rest.is_empty() {
        return Err("a key is missing".to_string());
    }
    let lower_key = rest.to_ascii_lowercase();
    if let Some(named) = canonical_named(&lower_key) {
        key.key = named.to_string();
        return Ok(key);
    }
    if let Some(alias) = alias_key(&lower_key) {
        key.key = alias.to_string();
        return Ok(key);
    }
    if is_fkey(&lower_key) {
        key.key = lower_key;
        return Ok(key);
    }
    let mut chars = rest.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return Err("a key is missing".to_string()),
    };
    if chars.next().is_some() {
        return Err(format!("\"{}\" is not a key", rest));
    }
    if first.is_control() {
        return Err("control characters are not keys".to_string());
    }
    if first == ' ' {
        key.key = "space".to_string();
    } else {
        key.key = lower_char(first).to_string();
    }
    Ok(key)
}

fn key_display_name(key: &str) -> String {
    match key {
        "tab" => "Tab".to_string(),
        "right" => "Right".to_string(),
        "left" => "Left".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "insert" => "Insert".to_string(),
        "delete" => "Delete".to_string(),
        "backspace" => "Backspace".to_string(),
        "space" => "Space".to_string(),
        "enter" => "Enter".to_string(),
        "esc" => "Esc".to_string(),
        "click" => "Click".to_string(),
        "middleclick" => "MiddleClick".to_string(),
        "rightclick" => "RightClick".to_string(),
        "button8" => "Button8".to_string(),
        "button9" => "Button9".to_string(),
        "1..9" => "1..9".to_string(),
        _ => {
            if is_fkey(key) {
                format!("F{}", &key[1..])
            } else if is_single_char(key) {
                let c = key.chars().next().unwrap_or('?');
                if c.is_alphabetic() {
                    c.to_uppercase().next().unwrap_or(c).to_string()
                } else {
                    c.to_string()
                }
            } else {
                key.to_string()
            }
        }
    }
}

impl Key {
    pub fn text(&self, prefix: &str, mac: bool) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.cmd {
            if mac {
                out.push_str("Cmd+");
            } else {
                out.push_str("Super+");
            }
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(&key_display_name(&self.key));
        if self.prefix {
            if prefix.is_empty() {
                format!("Prefix {}", out)
            } else {
                format!("{} {}", prefix, out)
            }
        } else {
            out
        }
    }

    pub fn matches(&self, p: &Press) -> bool {
        if self.ctrl != p.ctrl || self.alt != p.alt || self.cmd != p.cmd {
            return false;
        }
        if self.key == "1..9" {
            return self.shift == p.shift && is_digit_1_9(&p.name);
        }
        if self.key == "+" || self.key == "-" {
            return p.name == self.key;
        }
        if is_single_char(&self.key) {
            let c = self.key.chars().next().unwrap_or('\0');
            if !is_letter_or_digit(c) {
                return (p.name == self.key && self.shift == p.shift)
                    || (p.ch == Some(c) && !self.shift);
            }
        }
        p.name == self.key && self.shift == p.shift
    }

    pub fn overlaps(&self, o: &Key) -> bool {
        if self.prefix != o.prefix
            || self.ctrl != o.ctrl
            || self.alt != o.alt
            || self.cmd != o.cmd
        {
            return false;
        }
        if self.key == o.key {
            if self.key == "+" || self.key == "-" {
                return true;
            }
            return self.shift == o.shift;
        }
        if (self.key == "1..9" && is_digit_1_9(&o.key))
            || (o.key == "1..9" && is_digit_1_9(&self.key))
        {
            return self.shift == o.shift;
        }
        false
    }
}

pub fn key_of_press(p: &Press) -> Key {
    let mut key = Key {
        prefix: false,
        ctrl: p.ctrl,
        shift: p.shift,
        alt: p.alt,
        cmd: p.cmd,
        key: p.name.clone(),
    };
    if let Some(c) = p.ch {
        if !c.is_control() && c != ' ' && !is_letter_or_digit(c) {
            let folded = matches!(c, '?' | '<' | '>' | '=' | '_' | '{' | '}');
            let excluded = matches!(c, '/' | ',' | '.' | '+' | '-' | '[' | ']');
            if !folded && !excluded {
                key.key = c.to_string();
                key.shift = false;
                return key;
            }
        }
    }
    if p.ch == Some('+') || p.ch == Some('-') || p.name == "+" || p.name == "-" {
        if p.name == "+" || p.name == "-" {
            key.key = p.name.clone();
        } else if let Some(c) = p.ch {
            key.key = c.to_string();
        }
        key.shift = false;
        return key;
    }
    key.key = p.name.clone();
    key.shift = p.shift;
    key
}

pub fn fit(id: &str, key: &Key) -> Result<(), String> {
    if id == "plain-english" {
        return Err("Plain English has no key".to_string());
    }
    if id == "key_prefix" {
        if key.prefix {
            return Err("the prefix key cannot use the prefix".to_string());
        }
        if is_mouse(&key.key) {
            return Err("mouse buttons cannot be the prefix key".to_string());
        }
        if key.key == "1..9" {
            return Err("1..9 cannot be the prefix key".to_string());
        }
        if !(key.ctrl || key.alt || key.cmd || is_fkey(&key.key)) {
            return Err("the prefix key needs Ctrl, Alt, Cmd or an F key".to_string());
        }
        return Ok(());
    }
    if key.key == "click" {
        if id != "open-link" {
            return Err("Click is only for Open link".to_string());
        }
        if key.prefix {
            return Err("mouse buttons cannot use the prefix key".to_string());
        }
        if !(key.ctrl || key.alt || key.shift || key.cmd) {
            return Err("a plain click selects text".to_string());
        }
        return Ok(());
    }
    if id == "open-link" {
        return Err("Open link only takes Click".to_string());
    }
    if key.key == "1..9" && id != "goto-tab" {
        return Err("1..9 is only for Go to tab".to_string());
    }
    if id == "goto-tab" && key.key != "1..9" {
        return Err("Go to tab only takes 1..9".to_string());
    }
    if is_mouse(&key.key) && key.prefix {
        return Err("mouse buttons cannot use the prefix key".to_string());
    }
    if is_mouse(&key.key) {
        return Ok(());
    }
    if key.prefix {
        return Ok(());
    }
    let no_mod = !key.ctrl && !key.alt && !key.cmd && !key.shift;
    if no_mod {
        if is_fkey(&key.key) {
            return Ok(());
        }
        if matches!(id, "ghost-accept" | "ghost-word" | "ghost-hide")
            && matches!(key.key.as_str(), "tab" | "right" | "end" | "esc")
        {
            return Ok(());
        }
        return Err("needs Ctrl, Alt or Cmd: this key is for typing".to_string());
    }
    if key.shift && !key.ctrl && !key.alt && !key.cmd {
        if is_single_char(&key.key) || key.key == "space" || key.key == "backspace" {
            return Err("needs Ctrl, Alt or Cmd: this key is for typing".to_string());
        }
        return Ok(());
    }
    if key.key == "esc" && !key.alt && !key.cmd && !key.shift && key.ctrl {
        if matches!(id, "ghost-accept" | "ghost-word" | "ghost-hide") {
            return Ok(());
        }
        return Err("needs Ctrl, Alt or Cmd: this key is for typing".to_string());
    }
    Ok(())
}

pub fn note(key: &Key) -> Option<String> {
    if key.prefix || key.shift || key.alt || key.cmd {
        return None;
    }
    if !key.ctrl {
        return None;
    }
    if is_single_char(&key.key) {
        let c = key.key.chars().next().unwrap_or('\0');
        if c.is_alphabetic() {
            return Some(format!(
                "programs no longer get Ctrl+{}",
                c.to_uppercase().next().unwrap_or(c)
            ));
        }
    }
    None
}

pub fn parse_send(text: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('e') | Some('E') => out.push(27),
                Some('x') => {
                    let mut hex = String::new();
                    for _ in 0..2 {
                        match chars.next() {
                            Some(h) if h.is_ascii_hexdigit() => hex.push(h),
                            _ => return Err("\\x needs two hex digits".to_string()),
                        }
                    }
                    let v = u8::from_str_radix(&hex, 16)
                        .map_err(|_| "\\x needs two hex digits".to_string())?;
                    out.push(v);
                }
                Some('0') => {
                    let mut digits = String::new();
                    digits.push('0');
                    for _ in 0..2 {
                        match chars.peek() {
                            Some(d) if d.is_ascii_digit() => {
                                digits.push(*d);
                                chars.next();
                            }
                            _ => break,
                        }
                    }
                    if digits.len() == 3 {
                        if let Ok(v) = u8::from_str_radix(&digits, 8) {
                            out.push(v);
                        } else {
                            return Err("bad octal escape".to_string());
                        }
                    } else {
                        return Err("\\033 needs three octal digits".to_string());
                    }
                }
                Some('u') => {
                    let mut hex = String::new();
                    for _ in 0..4 {
                        match chars.next() {
                            Some(h) if h.is_ascii_hexdigit() => hex.push(h),
                            _ => return Err("\\u needs four hex digits".to_string()),
                        }
                    }
                    let v = u32::from_str_radix(&hex, 16)
                        .map_err(|_| "\\u needs four hex digits".to_string())?;
                    if v > 0x7f {
                        return Err("\\u must be ASCII".to_string());
                    }
                    out.push(v as u8);
                }
                Some('\\') => out.push(b'\\'),
                Some('a') => out.push(7),
                Some('b') => out.push(8),
                Some('t') => out.push(9),
                Some('r') => return Err("a key never presses Enter".to_string()),
                Some('n') => return Err("a key never presses Enter".to_string()),
                Some(other) => {
                    return Err(format!("unknown escape \\{}", other));
                }
                None => return Err("a backslash needs a character after it".to_string()),
            }
        } else if c == '^' && chars.peek() == Some(&'[') {
            chars.next();
            out.push(27);
        } else if c == '\u{1b}' {
            out.push(27);
        } else if c == '\r' || c == '\n' {
            return Err("a key never presses Enter".to_string());
        } else {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    if out.is_empty() {
        return Err("the send text is empty".to_string());
    }
    if out.len() > 64 {
        return Err("the send text is longer than 64 bytes".to_string());
    }
    if out.contains(&10) || out.contains(&13) || out.contains(&15) {
        return Err("a key never presses Enter".to_string());
    }
    let first = out[0];
    let one_control = out.len() == 1 && first < 32;
    if first != 27 && !one_control {
        return Err("the send text must start with ESC or be one control byte".to_string());
    }
    Ok(out)
}

pub fn clean_text(text: &str) -> String {
    let ends_space = text.ends_with(' ') || text.ends_with('\t');
    let mut one = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' || c == '\r' || c == '\t' {
            one.push(' ');
        } else {
            one.push(c);
        }
    }
    let mut cleaned = crate::voiceplan::clean_line(&one);
    if ends_space && !cleaned.is_empty() && !cleaned.ends_with(' ') {
        cleaned.push(' ');
    }
    if cleaned.chars().count() > 2000 {
        cleaned = cleaned.chars().take(2000).collect();
    }
    cleaned
}

enum Parsed {
    Off,
    Keys(Vec<Key>),
    Wrong,
}

fn parse_key_list(value: &Value, place: &str, problems: &mut Vec<Problem>) -> Parsed {
    match value {
        Value::Null => Parsed::Wrong,
        Value::String(s) => {
            if s.trim().is_empty() {
                return Parsed::Off;
            }
            let mut out = Vec::new();
            for part in s.split(" or ") {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                match parse_key(part) {
                    Ok(k) => out.push(k),
                    Err(e) => problems.push(Problem {
                        place: place.to_string(),
                        text: format!("{}: {}", part, e),
                        wrong: true,
                    }),
                }
            }
            Parsed::Keys(out)
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                return Parsed::Off;
            }
            let mut out = Vec::new();
            for item in arr {
                match item {
                    Value::String(s) => {
                        if s.trim().is_empty() {
                            continue;
                        }
                        for part in s.split(" or ") {
                            let part = part.trim();
                            if part.is_empty() {
                                continue;
                            }
                            match parse_key(part) {
                                Ok(k) => out.push(k),
                                Err(e) => problems.push(Problem {
                                    place: place.to_string(),
                                    text: format!("{}: {}", part, e),
                                    wrong: true,
                                }),
                            }
                        }
                    }
                    _ => problems.push(Problem {
                        place: place.to_string(),
                        text: "a key must be text".to_string(),
                        wrong: true,
                    }),
                }
            }
            Parsed::Keys(out)
        }
        _ => {
            problems.push(Problem {
                place: place.to_string(),
                text: "a key must be text or a list of text".to_string(),
                wrong: true,
            });
            Parsed::Wrong
        }
    }
}

fn parse_own_entry(
    value: &Value,
    index: usize,
    problems: &mut Vec<Problem>,
) -> Option<Own> {
    let n = index + 1;
    let place = format!("own {}", n);
    let obj = match value {
        Value::Object(o) => o,
        _ => {
            problems.push(Problem {
                place,
                text: "an own entry must be an object".to_string(),
                wrong: true,
            });
            return None;
        }
    };
    let key_val = match obj.get("key") {
        Some(v) => v,
        None => {
            problems.push(Problem {
                place,
                text: "an own entry needs a key".to_string(),
                wrong: true,
            });
            return None;
        }
    };
    let mut keys = Vec::new();
    let mut key_problems = Vec::new();
    match parse_key_list(key_val, &place, &mut key_problems) {
        Parsed::Keys(list) => {
            for k in list {
                match fit("own", &k) {
                    Ok(()) => keys.push(k),
                    Err(e) => key_problems.push(Problem {
                        place: place.clone(),
                        text: format!("{}: {}", k.text("Prefix", false), e),
                        wrong: true,
                    }),
                }
            }
        }
        Parsed::Off => {}
        Parsed::Wrong => {}
    }
    problems.extend(key_problems);
    if keys.is_empty() {
        problems.push(Problem {
            place,
            text: "an own entry needs a key".to_string(),
            wrong: true,
        });
        return None;
    }
    let has_text = obj.contains_key("text");
    let has_send = obj.contains_key("send");
    if has_text == has_send {
        problems.push(Problem {
            place,
            text: "an own entry needs exactly one of text or send".to_string(),
            wrong: true,
        });
        return None;
    }
    let what = if has_text {
        let raw = match obj.get("text") {
            Some(Value::String(s)) => s.clone(),
            _ => {
                problems.push(Problem {
                    place,
                    text: "text must be a string".to_string(),
                    wrong: true,
                });
                return None;
            }
        };
        let had_break = raw.contains('\n') || raw.contains('\r');
        let cleaned = clean_text(&raw);
        if cleaned.is_empty() {
            problems.push(Problem {
                place,
                text: "the text is empty".to_string(),
                wrong: true,
            });
            return None;
        }
        if had_break {
            problems.push(Problem {
                place,
                text: "no Enter in a key: the line breaks are gone".to_string(),
                wrong: false,
            });
        }
        What::Text(cleaned)
    } else {
        let raw = match obj.get("send") {
            Some(Value::String(s)) => s.clone(),
            _ => {
                problems.push(Problem {
                    place,
                    text: "send must be a string".to_string(),
                    wrong: true,
                });
                return None;
            }
        };
        match parse_send(&raw) {
            Ok(bytes) => What::Send(bytes),
            Err(e) => {
                problems.push(Problem {
                    place,
                    text: e,
                    wrong: true,
                });
                return None;
            }
        }
    };
    Some(Own { n, keys, what })
}

fn tmux_keys() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("new-tab", vec!["C"]),
        ("next-tab", vec!["N"]),
        ("prev-tab", vec!["P"]),
        ("goto-tab", vec!["1..9"]),
        ("split-right", vec!["%"]),
        ("split-down", vec!["\""]),
        ("next-pane", vec!["O", "Right", "Down"]),
        ("prev-pane", vec![";", "Left", "Up"]),
        ("close-pane", vec!["X"]),
        ("pane-zoom", vec!["Z"]),
        ("copy-mode", vec!["["]),
        ("find", vec!["/"]),
        ("paste", vec!["]"]),
        ("shortcuts", vec!["?"]),
        ("palette", vec![":"]),
        ("settings", vec![","]),
        ("pane-to-tab", vec!["!"]),
        ("pane-swap", vec!["}"]),
        ("pane-turn", vec!["Space"]),
        ("find-tab", vec!["W"]),
        ("pane-left", vec!["Ctrl+Left"]),
        ("pane-right", vec!["Ctrl+Right"]),
        ("pane-up", vec!["Ctrl+Up"]),
        ("pane-down", vec!["Ctrl+Down"]),
    ]
}

fn fallback_prefix() -> Key {
    Key {
        prefix: false,
        ctrl: true,
        shift: false,
        alt: false,
        cmd: false,
        key: "b".to_string(),
    }
}

pub fn resolve(rows: &[Row], user: &Value, set: &str, prefix: &str, mac: bool) -> Keys {
    let mut keys = Keys {
        prefix: None,
        actions: Vec::new(),
        changed: BTreeSet::new(),
        mine: BTreeSet::new(),
        own: Vec::new(),
        problems: Vec::new(),
        mac,
        defaults: Vec::new(),
    };

    // 1. Prefix
    let mut prefix_key = match parse_key(prefix) {
        Ok(k) => match fit("key_prefix", &k) {
            Ok(()) => k,
            Err(e) => {
                keys.problems.push(Problem {
                    place: "key_prefix".to_string(),
                    text: format!("{}: {}", prefix, e),
                    wrong: true,
                });
                fallback_prefix()
            }
        },
        Err(e) => {
            keys.problems.push(Problem {
                place: "key_prefix".to_string(),
                text: format!("{}: {}", prefix, e),
                wrong: true,
            });
            fallback_prefix()
        }
    };
    prefix_key.prefix = false;

    // 2. Defaults
    let mut defaults: Vec<(String, Vec<Key>)> = Vec::new();
    for row in rows {
        let mut list = Vec::new();
        if !row.keys.trim().is_empty() {
            for part in row.keys.split(" or ") {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if let Ok(k) = parse_key(part) {
                    list.push(k);
                }
            }
        }
        defaults.push((row.id.clone(), list));
    }
    keys.defaults = defaults.clone();

    // 3. User entries
    let user_obj = match user {
        Value::Null => None,
        Value::Object(o) => Some(o),
        _ => {
            keys.problems.push(Problem {
                place: "keys".to_string(),
                text: "keys must be an object".to_string(),
                wrong: true,
            });
            None
        }
    };

    let mut final_actions: Vec<(String, Vec<Key>)> = defaults.clone();
    let mut user_keys_by_id: HashMap<String, Vec<Key>> = HashMap::new();

    if let Some(obj) = user_obj {
        for row in rows {
            if row.id == "own" {
                continue;
            }
            if let Some(val) = obj.get(&row.id) {
                if val.is_null() {
                    continue;
                }
                let mut probs = Vec::new();
                match parse_key_list(val, &row.id, &mut probs) {
                    Parsed::Off => {
                        keys.problems.extend(probs);
                        user_keys_by_id.insert(row.id.clone(), Vec::new());
                    }
                    Parsed::Keys(list) => {
                        keys.problems.extend(probs);
                        let mut good = Vec::new();
                        for k in list {
                            match fit(&row.id, &k) {
                                Ok(()) => good.push(k),
                                Err(e) => keys.problems.push(Problem {
                                    place: row.id.clone(),
                                    text: format!("{}: {}", k.text("Prefix", mac), e),
                                    wrong: true,
                                }),
                            }
                        }
                        if row.id == "word-move" || row.id == "line-move" {
                            if !good.is_empty() && good.len() != 2 {
                                keys.problems.push(Problem {
                                    place: row.id.clone(),
                                    text: "needs exactly two keys: left, then right".to_string(),
                                    wrong: true,
                                });
                                good.clear();
                            }
                        }
                        if !good.is_empty() {
                            user_keys_by_id.insert(row.id.clone(), good);
                        }
                    }
                    Parsed::Wrong => {
                        keys.problems.extend(probs);
                    }
                }
            }
        }
        for (id, _) in obj.iter() {
            if id == "own" {
                continue;
            }
            if !rows.iter().any(|r| r.id == *id) {
                let cut: String = id.chars().take(40).collect();
                keys.problems.push(Problem {
                    place: cut,
                    text: "no action has this name".to_string(),
                    wrong: true,
                });
            }
        }
    }

    // Apply user keys to final actions
    for (id, list) in user_keys_by_id.iter() {
        if let Some(slot) = final_actions.iter_mut().find(|(rid, _)| rid == id) {
            slot.1 = list.clone();
        }
    }

    // 4. Two user keys overlap: first keeps it
    let mut seen_user: Vec<(Key, String)> = Vec::new();
    for row in rows {
        if row.id == "own" {
            continue;
        }
        if let Some(list) = user_keys_by_id.get(&row.id).cloned() {
            let mut kept = Vec::new();
            for k in list {
                let mut lost = false;
                for (other, owner) in &seen_user {
                    if k.overlaps(other) {
                        keys.problems.push(Problem {
                            place: row.id.clone(),
                            text: format!("{} is already {}", k.text("Prefix", mac), owner),
                            wrong: true,
                        });
                        lost = true;
                        break;
                    }
                }
                if !lost {
                    seen_user.push((k.clone(), row.label.clone()));
                    kept.push(k);
                }
            }
            user_keys_by_id.insert(row.id.clone(), kept.clone());
            if let Some(slot) = final_actions.iter_mut().find(|(rid, _)| *rid == row.id) {
                slot.1 = kept;
            }
        }
    }

    // 5. Own entries
    if let Some(obj) = user_obj {
        if let Some(own_val) = obj.get("own") {
            match own_val {
                Value::Array(arr) => {
                    let limit = arr.len().min(100);
                    for (i, item) in arr.iter().take(limit).enumerate() {
                        if let Some(own) = parse_own_entry(item, i, &mut keys.problems) {
                            keys.own.push(own);
                        }
                    }
                    if arr.len() > 100 {
                        keys.problems.push(Problem {
                            place: "own".to_string(),
                            text: "at most 100 own entries".to_string(),
                            wrong: true,
                        });
                    }
                }
                _ => keys.problems.push(Problem {
                    place: "own".to_string(),
                    text: "own must be a list".to_string(),
                    wrong: true,
                }),
            }
        }
    }

    // Own keys overlap each other and user keys
    let mut own_kept: Vec<Own> = Vec::new();
    for own in keys.own.clone().into_iter() {
        let mut kept_keys = Vec::new();
        for k in own.keys {
            let mut lost = false;
            for (other, owner) in &seen_user {
                if k.overlaps(other) {
                    keys.problems.push(Problem {
                        place: format!("own {}", own.n),
                        text: format!("{} is already {}", k.text("Prefix", mac), owner),
                        wrong: true,
                    });
                    lost = true;
                    break;
                }
            }
            if !lost {
                seen_user.push((k.clone(), format!("your own entry {}", own.n)));
                kept_keys.push(k);
            }
        }
        if !kept_keys.is_empty() {
            own_kept.push(Own {
                n: own.n,
                keys: kept_keys,
                what: own.what,
            });
        }
    }
    keys.own = own_kept;

    // 6. tmux set
    if set == "tmux" {
        for (id, texts) in tmux_keys() {
            if !rows.iter().any(|r| r.id == id) {
                continue;
            }
            if user_keys_by_id.contains_key(id) {
                continue;
            }
            let mut add = Vec::new();
            for t in texts {
                let text = format!("Prefix {}", t);
                if let Ok(k) = parse_key(&text) {
                    if fit(id, &k).is_ok() {
                        let mut overlap = false;
                        for (other, _) in &seen_user {
                            if k.overlaps(other) {
                                overlap = true;
                                break;
                            }
                        }
                        if !overlap {
                            add.push(k);
                        }
                    }
                }
            }
            if let Some(slot) = final_actions.iter_mut().find(|(rid, _)| rid == id) {
                for k in add {
                    if !slot.1.iter().any(|x| x.overlaps(&k)) {
                        slot.1.push(k);
                    }
                }
            }
        }
    } else if set != "" && set != "vaanam" {
        keys.problems.push(Problem {
            place: "key_set".to_string(),
            text: format!("unknown key set: {}", set),
            wrong: true,
        });
    }

    // 7. Prefix in use, user/own keys that overlap it lose it
    let prefix_in_use = final_actions
        .iter()
        .any(|(_, list)| list.iter().any(|k| k.prefix))
        || keys.own.iter().any(|o| o.keys.iter().any(|k| k.prefix));
    if prefix_in_use {
        keys.prefix = Some(prefix_key.clone());
    }
    if let Some(pk) = keys.prefix.clone() {
        for row in rows {
            if row.id == "own" {
                continue;
            }
            if let Some(list) = user_keys_by_id.get(&row.id).cloned() {
                let mut kept = Vec::new();
                for k in list {
                    if k.overlaps(&pk) {
                        keys.problems.push(Problem {
                            place: row.id.clone(),
                            text: format!("{} is already the prefix key", k.text("Prefix", mac)),
                            wrong: true,
                        });
                    } else {
                        kept.push(k);
                    }
                }
                user_keys_by_id.insert(row.id.clone(), kept.clone());
                if let Some(slot) = final_actions.iter_mut().find(|(rid, _)| *rid == row.id) {
                    slot.1 = kept;
                }
            }
        }
        let mut own_kept2: Vec<Own> = Vec::new();
        for own in keys.own.clone().into_iter() {
            let mut kept_keys = Vec::new();
            for k in own.keys {
                if k.overlaps(&pk) {
                    keys.problems.push(Problem {
                        place: format!("own {}", own.n),
                        text: format!("{} is already the prefix key", k.text("Prefix", mac)),
                        wrong: true,
                    });
                } else {
                    kept_keys.push(k);
                }
            }
            if !kept_keys.is_empty() {
                own_kept2.push(Own {
                    n: own.n,
                    keys: kept_keys,
                    what: own.what,
                });
            }
        }
        keys.own = own_kept2;
    }

    // Build user_all from remaining user keys and own keys, in row order then own
    let mut user_all: Vec<(Key, String)> = Vec::new();
    for row in rows {
        if row.id == "own" {
            continue;
        }
        if let Some(list) = user_keys_by_id.get(&row.id) {
            for k in list {
                user_all.push((k.clone(), row.label.clone()));
            }
        }
    }
    for own in keys.own.iter() {
        for k in &own.keys {
            user_all.push((k.clone(), format!("your own entry {}", own.n)));
        }
    }

    // Default keys (and tmux keys) that overlap user keys, own keys or prefix
    for row in rows {
        if row.id == "own" {
            continue;
        }
        if user_keys_by_id.contains_key(&row.id) {
            continue;
        }
        if let Some(slot) = final_actions.iter_mut().find(|(rid, _)| rid == &row.id) {
            let mut kept = Vec::new();
            for k in slot.1.clone() {
                let mut owner: Option<String> = None;
                for (uk, uo) in &user_all {
                    if k.overlaps(uk) {
                        owner = Some(uo.clone());
                        break;
                    }
                }
                if owner.is_none() {
                    if let Some(pk) = &keys.prefix {
                        if k.overlaps(pk) {
                            owner = Some("the prefix key".to_string());
                        }
                    }
                }
                if let Some(o) = owner {
                    keys.problems.push(Problem {
                        place: row.id.clone(),
                        text: format!("{} now belongs to {}", k.text("Prefix", mac), o),
                        wrong: false,
                    });
                } else {
                    kept.push(k);
                }
            }
            slot.1 = kept;
        }
    }

    // 8. prefix Some only when used
    let prefix_used = final_actions
        .iter()
        .any(|(_, list)| list.iter().any(|k| k.prefix))
        || keys.own.iter().any(|o| o.keys.iter().any(|k| k.prefix));
    if prefix_used {
        keys.prefix = Some(prefix_key);
    } else {
        keys.prefix = None;
    }

    // changed and mine
    for (id, list) in final_actions.iter() {
        let def = defaults
            .iter()
            .find(|(did, _)| did == id)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        if *list != def {
            keys.changed.insert(id.clone());
        }
    }
    for row in rows {
        if user_keys_by_id.contains_key(&row.id) {
            keys.mine.insert(row.id.clone());
        }
    }
    for id in keys.mine.clone() {
        keys.changed.insert(id);
    }

    // notes for user keys, in row order then own
    for row in rows {
        if row.id == "own" {
            continue;
        }
        if let Some(list) = user_keys_by_id.get(&row.id) {
            for k in list {
                if let Some(n) = note(k) {
                    keys.problems.push(Problem {
                        place: row.id.clone(),
                        text: n,
                        wrong: false,
                    });
                }
            }
        }
    }
    for own in keys.own.iter() {
        for k in &own.keys {
            if let Some(n) = note(k) {
                keys.problems.push(Problem {
                    place: format!("own {}", own.n),
                    text: n,
                    wrong: false,
                });
            }
        }
    }

    keys.actions = final_actions;
    keys
}

impl Keys {
    pub fn find(&self, p: &Press, after_prefix: bool) -> Option<Hit> {
        for (i, own) in self.own.iter().enumerate() {
            for k in &own.keys {
                if k.prefix != after_prefix {
                    continue;
                }
                if k.matches(p) {
                    return Some(Hit::Own(i));
                }
            }
        }
        let mut order: Vec<usize> = Vec::new();
        for (i, (id, _)) in self.actions.iter().enumerate() {
            if self.changed.contains(id) {
                order.push(i);
            }
        }
        for (i, (id, _)) in self.actions.iter().enumerate() {
            if !self.changed.contains(id) {
                order.push(i);
            }
        }
        for i in order {
            let (id, list) = &self.actions[i];
            for (idx, k) in list.iter().enumerate() {
                if k.prefix != after_prefix {
                    continue;
                }
                if k.matches(p) {
                    let digit = if k.key == "1..9" {
                        p.name.parse::<usize>().ok()
                    } else {
                        None
                    };
                    return Some(Hit::Action {
                        id: id.clone(),
                        index: idx,
                        digit,
                        prefix: k.prefix,
                    });
                }
            }
        }
        None
    }

    pub fn is_prefix(&self, p: &Press) -> bool {
        match &self.prefix {
            Some(k) => k.matches(p),
            None => false,
        }
    }

    pub fn default_owner(&self, p: &Press) -> Option<&str> {
        for (id, list) in &self.defaults {
            for k in list {
                if !k.prefix && k.matches(p) {
                    return Some(id.as_str());
                }
            }
        }
        None
    }

    pub fn overrides(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let ptext = self.prefix_text();
        for id in &self.changed {
            if let Some((_, list)) = self.actions.iter().find(|(rid, _)| rid == id) {
                let texts: Vec<String> = list
                    .iter()
                    .map(|k| k.text(&ptext, self.mac))
                    .collect();
                out.insert(id.clone(), texts.join(" or "));
            }
        }
        out
    }

    pub fn owner_of(&self, key: &Key, not: &str) -> Option<String> {
        for (id, list) in &self.actions {
            if id == not {
                continue;
            }
            for k in list {
                if k.overlaps(key) {
                    return Some(id.clone());
                }
            }
        }
        for own in self.own.iter() {
            if not == format!("own {}", own.n) {
                continue;
            }
            for k in &own.keys {
                if k.overlaps(key) {
                    return Some(format!("own {}", own.n));
                }
            }
        }
        if let Some(pk) = &self.prefix {
            if not != "key_prefix" && pk.overlaps(key) {
                return Some("key_prefix".to_string());
            }
        }
        None
    }

    pub fn prefix_text(&self) -> String {
        match &self.prefix {
            Some(k) => k.text("", self.mac),
            None => String::new(),
        }
    }
}

pub fn edit(root: &mut Map<String, Value>, id: &str, key: Option<&str>) {
    if id == "key_prefix" {
        match key {
            Some(k) => {
                root.insert("key_prefix".to_string(), Value::String(k.to_string()));
            }
            None => {
                root.remove("key_prefix");
            }
        }
        return;
    }
    let keys_val = root
        .entry("keys".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !keys_val.is_object() {
        *keys_val = Value::Object(Map::new());
    }
    let obj = match keys_val.as_object_mut() {
        Some(o) => o,
        None => return,
    };
    match key {
        Some(k) => {
            obj.insert(id.to_string(), Value::String(k.to_string()));
            if k.trim().is_empty() {
                return;
            }
            if let Some(new_key) = parse_key(k).ok() {
                for (other_id, val) in obj.iter_mut() {
                    if other_id == id || other_id == "own" {
                        continue;
                    }
                    match val {
                        Value::String(s) => {
                            let parts: Vec<&str> = s.split(" or ").collect();
                            let kept: Vec<&str> = parts
                                .into_iter()
                                .filter(|p| match parse_key(p.trim()) {
                                    Ok(k) => !k.overlaps(&new_key),
                                    Err(_) => true,
                                })
                                .collect();
                            if kept.is_empty() {
                                *s = String::new();
                            } else {
                                *s = kept.join(" or ");
                            }
                        }
                        Value::Array(arr) => {
                            let mut new_arr: Vec<Value> = Vec::new();
                            for v in arr.iter() {
                                match v {
                                    Value::String(s) => {
                                        let parts: Vec<&str> = s.split(" or ").collect();
                                        let kept: Vec<&str> = parts
                                            .into_iter()
                                            .filter(|p| match parse_key(p.trim()) {
                                                Ok(k) => !k.overlaps(&new_key),
                                                Err(_) => true,
                                            })
                                            .collect();
                                        if kept.is_empty() {
                                            new_arr.push(Value::String(String::new()));
                                        } else {
                                            new_arr.push(Value::String(kept.join(" or ")));
                                        }
                                    }
                                    other => new_arr.push(other.clone()),
                                }
                            }
                            *arr = new_arr;
                            if arr.is_empty() {
                                *val = Value::String(String::new());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        None => {
            obj.remove(id);
        }
    }
    if obj.is_empty() {
        root.remove("keys");
    }
}

pub fn give_back(root: &mut Map<String, Value>, id: &str) {
    if id == "*" {
        if let Some(Value::Object(obj)) = root.get_mut("keys") {
            let keys: Vec<String> = obj.keys().cloned().collect();
            for k in keys {
                if k != "own" {
                    obj.remove(&k);
                }
            }
            if obj.is_empty() {
                root.remove("keys");
            }
        }
        root.remove("key_prefix");
        return;
    }
    edit(root, id, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rows() -> Vec<Row> {
        vec![
            Row { id: "new-tab".into(), label: "New tab".into(), keys: "Ctrl+Shift+T".into() },
            Row { id: "zen".into(), label: "Zen mode".into(), keys: "Ctrl+Shift+Z".into() },
            Row { id: "goto-tab".into(), label: "Go to tab".into(), keys: "Alt+1..9".into() },
            Row { id: "ghost-accept".into(), label: "Accept suggestion".into(), keys: "Tab or Right or End".into() },
            Row { id: "next-pane".into(), label: "Next pane".into(), keys: "Alt+Right or Alt+Down".into() },
            Row { id: "split-right".into(), label: "Split right".into(), keys: "Ctrl+Shift+D".into() },
            Row { id: "word-move".into(), label: "Move by word".into(), keys: "".into() },
            Row { id: "open-link".into(), label: "Open link".into(), keys: "Ctrl+Click".into() },
            Row { id: "complete".into(), label: "Complete".into(), keys: "Ctrl+Space".into() },
        ]
    }

    fn press(ctrl: bool, shift: bool, alt: bool, cmd: bool, name: &str, ch: Option<char>) -> Press {
        Press { ctrl, shift, alt, cmd, name: name.to_string(), ch }
    }

    #[test]
    fn parse_plus() {
        let k = parse_key("Ctrl++").unwrap();
        assert!(k.ctrl);
        assert_eq!(k.key, "+");
        assert_eq!(k.text("Prefix", false), "Ctrl++");
    }

    #[test]
    fn parse_prefix_percent() {
        let k = parse_key("Prefix %").unwrap();
        assert!(k.prefix);
        assert_eq!(k.key, "%");
        assert_eq!(k.text("Prefix", false), "Prefix %");
    }

    #[test]
    fn parse_prefix_quote() {
        let k = parse_key("Prefix \"").unwrap();
        assert!(k.prefix);
        assert_eq!(k.key, "\"");
    }

    #[test]
    fn parse_prefix_shift_d() {
        let k = parse_key("prefix shift+d").unwrap();
        assert!(k.prefix && k.shift);
        assert_eq!(k.key, "d");
    }

    #[test]
    fn parse_unicode_no_panic() {
        let _ = parse_key("தமிழ்");
        let _ = parse_key("😀");
        let k = parse_key("😀").unwrap();
        assert_eq!(k.key, "😀");
    }

    #[test]
    fn round_trip_text() {
        for t in ["Ctrl+Shift+T", "Alt+1..9", "Ctrl++", "Prefix %", "F5", "Ctrl+Click"] {
            let k = parse_key(t).unwrap();
            let s = k.text("Prefix", false);
            let k2 = parse_key(&s).unwrap();
            assert_eq!(k, k2, "round trip {}", t);
        }
    }

    #[test]
    fn key_of_press_matches() {
        let cases = vec![
            press(true, true, false, false, "/", Some('?')),
            press(true, true, false, false, "%", Some('%')),
            press(false, false, false, false, "f5", None),
            press(false, false, true, false, "a", Some('a')),
            press(true, false, false, false, "+", Some('=')),
            press(true, false, false, false, "space", Some(' ')),
            press(false, false, false, false, "tab", None),
        ];
        for p in cases {
            let k = key_of_press(&p);
            assert!(k.matches(&p), "press {:?} key {:?}", p, k);
        }
    }

    #[test]
    fn typo_keeps_default() {
        let user = json!({"new-tab": "Foo+Q"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let list = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "t");
        assert!(!k.mine.contains("new-tab"));
        assert!(k.problems.iter().any(|p| p.place == "new-tab"));
    }

    #[test]
    fn empty_switches_off() {
        let user = json!({"zen": ""});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let list = k.actions.iter().find(|(id, _)| id == "zen").unwrap().1.clone();
        assert!(list.is_empty());
        assert!(k.mine.contains("zen"));
    }

    #[test]
    fn user_beats_default_with_note() {
        let user = json!({"zen": "Ctrl+Shift+T"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let nt = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert!(nt.is_empty());
        assert!(k.problems.iter().any(|p| !p.wrong && p.text.contains("Zen mode")));
    }

    #[test]
    fn two_user_keys_same() {
        let user = json!({"new-tab": "Ctrl+Shift+X", "zen": "Ctrl+Shift+X"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        assert!(k.problems.iter().any(|p| p.wrong && p.text.contains("already")));
    }

    #[test]
    fn unknown_id() {
        let user = json!({"nope": "Ctrl+Shift+X"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        assert!(k.problems.iter().any(|p| p.place == "nope"));
    }

    #[test]
    fn wrong_types_no_panic() {
        for v in [json!(42), json!({"a": 1}), json!(true), json!([1, 2])] {
            let _ = resolve(&rows(), &v, "", "Ctrl+B", false);
        }
    }

    #[test]
    fn tmux_adds_not_replaces() {
        let k = resolve(&rows(), &json!({}), "tmux", "Ctrl+B", false);
        let nt = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert!(nt.iter().any(|x| x.key == "t"));
        assert!(nt.iter().any(|x| x.prefix && x.key == "c"));
    }

    #[test]
    fn tmux_keys_match_real_table() {
        for mac in [false, true] {
            let rows = crate::keymap::rows(mac);
            let k = resolve(&rows, &json!({}), "tmux", "Ctrl+B", mac);
            for (id, _) in tmux_keys() {
                assert!(
                    rows.iter().any(|r| r.id == id),
                    "missing id {} in table (mac={})",
                    id,
                    mac
                );
            }
            let mut prefix_keys: Vec<(Key, String)> = Vec::new();
            for (id, list) in &k.actions {
                for key in list {
                    if key.prefix {
                        for (other, other_id) in &prefix_keys {
                            assert!(
                                !key.overlaps(other),
                                "prefix key {} used by {} and {}",
                                key.text("Prefix", mac),
                                other_id,
                                id
                            );
                        }
                        prefix_keys.push((key.clone(), id.clone()));
                    }
                }
            }
            let wrong: Vec<&Problem> = k.problems.iter().filter(|p| p.wrong).collect();
            assert!(
                wrong.is_empty(),
                "wrong problems for mac={}: {:?}",
                mac,
                wrong
            );
        }
    }

    #[test]
    fn user_replaces_set_key() {
        let user = json!({"new-tab": "Ctrl+Shift+N"});
        let k = resolve(&rows(), &user, "tmux", "Ctrl+B", false);
        let nt = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert_eq!(nt.len(), 1);
        assert_eq!(nt[0].key, "n");
    }

    #[test]
    fn prefix_none_without_prefix_keys() {
        let k = resolve(&rows(), &json!({}), "", "Ctrl+B", false);
        assert!(k.prefix.is_none());
    }

    #[test]
    fn prefix_changed_written_in_overrides() {
        let user = json!({"new-tab": "Prefix C"});
        let k = resolve(&rows(), &user, "", "Ctrl+A", false);
        assert!(k.prefix.is_some());
        let ov = k.overrides();
        assert_eq!(ov.get("new-tab").map(|s| s.as_str()), Some("Ctrl+A C"));
    }

    #[test]
    fn send_refuses_enter() {
        for s in ["\\r", "\\n", "\\x0d", "\\x0f"] {
            assert!(parse_send(s).is_err(), "{}", s);
        }
    }

    #[test]
    fn own_text_loses_line_break() {
        let user = json!({"own": [{"key": "Ctrl+Alt+G", "text": "git status\n"}]});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        assert!(k.problems.iter().any(|p| !p.wrong && p.text.contains("line breaks")));
        match &k.own[0].what {
            What::Text(t) => assert!(!t.contains('\n')),
            _ => panic!("expected text"),
        }
    }

    #[test]
    fn edit_takes_key_from_other() {
        let mut root = serde_json::Map::new();
        root.insert("keys".into(), json!({"new-tab": "Ctrl+Shift+T", "zen": "Ctrl+Shift+Z"}));
        edit(&mut root, "zen", Some("Ctrl+Shift+T"));
        let keys = root.get("keys").unwrap().as_object().unwrap();
        assert_eq!(keys.get("new-tab").unwrap().as_str(), Some(""));
    }

    #[test]
    fn give_back_star_keeps_own() {
        let mut root = serde_json::Map::new();
        root.insert("keys".into(), json!({"new-tab": "Ctrl+Shift+N", "own": [{"key": "F5", "text": "x"}]}));
        root.insert("key_prefix".into(), json!("Ctrl+A"));
        give_back(&mut root, "*");
        let keys = root.get("keys").unwrap().as_object().unwrap();
        assert!(keys.contains_key("own"));
        assert!(!keys.contains_key("new-tab"));
        assert!(!root.contains_key("key_prefix"));
    }

    #[test]
    fn fit_click_rules() {
        let k = parse_key("Ctrl+Click").unwrap();
        assert!(fit("open-link", &k).is_ok());
        assert!(fit("new-tab", &k).is_err());
        let plain = parse_key("Click").unwrap();
        assert!(fit("open-link", &plain).is_err());
    }

    #[test]
    fn fit_goto_tab() {
        let k = parse_key("Alt+1..9").unwrap();
        assert!(fit("goto-tab", &k).is_ok());
        assert!(fit("new-tab", &k).is_err());
        let one = parse_key("Alt+1").unwrap();
        assert!(fit("goto-tab", &one).is_err());
    }

    #[test]
    fn fit_typing_key() {
        let k = parse_key("a").unwrap();
        assert!(fit("new-tab", &k).is_err());
        let f = parse_key("F5").unwrap();
        assert!(fit("new-tab", &f).is_ok());
    }

    #[test]
    fn fit_prefix_key() {
        let k = parse_key("Ctrl+B").unwrap();
        assert!(fit("key_prefix", &k).is_ok());
        let plain = parse_key("b").unwrap();
        assert!(fit("key_prefix", &plain).is_err());
    }

    #[test]
    fn note_ctrl_c() {
        let k = parse_key("Ctrl+C").unwrap();
        assert_eq!(note(&k).as_deref(), Some("programs no longer get Ctrl+C"));
    }

    #[test]
    fn clean_text_one_line() {
        let s = clean_text("hello\nworld\t");
        assert!(!s.contains('\n'));
        assert!(s.ends_with(' '));
    }

    #[test]
    fn find_order_changed_first() {
        let user = json!({"zen": "Ctrl+Shift+T"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let p = press(true, true, false, false, "t", Some('T'));
        let hit = k.find(&p, false).unwrap();
        match hit {
            Hit::Action { id, .. } => assert_eq!(id, "zen"),
            _ => panic!("expected action"),
        }
    }

    #[test]
    fn default_owner_works() {
        let k = resolve(&rows(), &json!({}), "", "Ctrl+B", false);
        let p = press(true, true, false, false, "t", Some('T'));
        assert_eq!(k.default_owner(&p), Some("new-tab"));
    }

    #[test]
    fn owner_of_finds_other() {
        let k = resolve(&rows(), &json!({}), "", "Ctrl+B", false);
        let key = parse_key("Ctrl+Shift+T").unwrap();
        assert_eq!(k.owner_of(&key, "zen").as_deref(), Some("new-tab"));
    }

    #[test]
    fn mac_text_uses_cmd() {
        let k = parse_key("Cmd+T").unwrap();
        assert_eq!(k.text("Prefix", true), "Cmd+T");
        assert_eq!(k.text("Prefix", false), "Super+T");
    }

    #[test]
    fn user_key_survives_step7() {
        let user = json!({"new-tab": "F6"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let list = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "f6");
    }

    #[test]
    fn user_keys_overlap_own_keeps_both() {
        let user = json!({"new-tab": ["F6", "F7"], "zen": "F7"});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        let nt = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        let zen = k.actions.iter().find(|(id, _)| id == "zen").unwrap().1.clone();
        assert_eq!(nt.len(), 2);
        assert!(zen.is_empty());
        let hits: Vec<&Problem> = k
            .problems
            .iter()
            .filter(|p| p.wrong && p.text.contains("F7 is already New tab"))
            .collect();
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn resolve_is_deterministic() {
        let user = json!({"new-tab": "F6", "zen": "F6", "own": [{"key": "F5", "text": "x"}]});
        let a = resolve(&rows(), &user, "tmux", "Ctrl+B", false);
        let b = resolve(&rows(), &user, "tmux", "Ctrl+B", false);
        assert_eq!(a.problems, b.problems);
    }

    #[test]
    fn own_number_after_dropped_entry() {
        let user = json!({"own": [
            {"key": "a", "text": "x"},
            {"key": "F5", "text": "y"}
        ]});
        let k = resolve(&rows(), &user, "", "Ctrl+B", false);
        assert_eq!(k.own.len(), 1);
        assert_eq!(k.own[0].n, 2);
        assert!(k.problems.iter().any(|p| p.place == "own 1"));
    }

    #[test]
    fn prefix_space_takes_complete_key() {
        let user = json!({"new-tab": "Prefix C"});
        let k = resolve(&rows(), &user, "tmux", "Ctrl+Space", false);
        let complete = k.actions.iter().find(|(id, _)| id == "complete").unwrap().1.clone();
        assert!(complete.is_empty());
        assert!(k.problems.iter().any(|p| !p.wrong && p.text.contains("the prefix key")));
    }

    #[test]
    fn user_key_overlaps_prefix_loses() {
        let user = json!({"new-tab": "Ctrl+B"});
        let k = resolve(&rows(), &user, "tmux", "Ctrl+B", false);
        let nt = k.actions.iter().find(|(id, _)| id == "new-tab").unwrap().1.clone();
        assert!(nt.is_empty());
        assert!(k.problems.iter().any(|p| p.wrong && p.text.contains("prefix key")));
    }

    #[test]
    fn mac_cmd_alt_text() {
        let k = parse_key("Cmd+Alt+T").unwrap();
        assert_eq!(k.text("Prefix", true), "Cmd+Alt+T");
        assert_eq!(k.text("Prefix", false), "Super+Alt+T");
    }

    #[test]
    fn key_of_press_all_ascii() {
        for code in 0x21u8..=0x7e {
            let c = code as char;
            for shift in [false, true] {
                let name = key_name("", Some(c), shift);
                let p = press(true, shift, false, false, &name, Some(c));
                let k = key_of_press(&p);
                assert!(k.matches(&p), "char {:?} shift {} name {}", c, shift, name);
            }
        }
    }
}
