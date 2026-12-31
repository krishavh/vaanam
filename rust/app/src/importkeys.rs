//! Import key settings from kitty, Ghostty and WezTerm configs (pure logic).

use crate::userkeys::{clean_text, fit, parse_key, parse_send, Key, What};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Imported {
    pub actions: Vec<(String, Vec<String>)>,
    pub own: Vec<(String, What)>,
    pub skipped: Vec<String>,
}

impl Imported {
    pub fn prefix(&self) -> Option<String> {
        self.actions
            .iter()
            .find(|(id, _)| id == "key_prefix")
            .and_then(|(_, keys)| keys.first().cloned())
    }

    pub fn to_value(&self) -> Option<Value> {
        let mut obj = Map::new();
        for (id, keys) in &self.actions {
            if id == "key_prefix" || keys.is_empty() {
                continue;
            }
            if keys.len() == 1 {
                obj.insert(id.clone(), Value::String(keys[0].clone()));
            } else {
                obj.insert(
                    id.clone(),
                    Value::Array(keys.iter().cloned().map(Value::String).collect()),
                );
            }
        }
        if !self.own.is_empty() {
            let mut arr = Vec::new();
            for (key, what) in &self.own {
                let mut item = Map::new();
                item.insert("key".to_string(), Value::String(key.clone()));
                match what {
                    What::Text(text) => {
                        item.insert("text".to_string(), Value::String(text.clone()));
                    }
                    What::Send(bytes) => {
                        item.insert("send".to_string(), Value::String(encode_send(bytes)));
                    }
                }
                arr.push(Value::Object(item));
            }
            obj.insert("own".to_string(), Value::Array(arr));
        }
        if obj.is_empty() {
            None
        } else {
            Some(Value::Object(obj))
        }
    }

    pub fn describe(&self) -> String {
        let keys: usize = self.actions.iter().map(|(_, k)| k.len()).sum();
        let own = self.own.len();
        let skipped = self.skipped.len();
        if keys == 0 && own == 0 && skipped == 0 {
            return String::new();
        }
        let key_word = if keys == 1 { "key" } else { "keys" };
        let own_word = if own == 1 { "own entry" } else { "own entries" };
        format!("{} {}, {} {}, {} skipped", keys, key_word, own, own_word, skipped)
    }
}

fn encode_send(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            27 => out.push_str("\\e"),
            b'\\' => out.push_str("\\\\"),
            32..=126 => out.push(b as char),
            _ => out.push_str(&format!("\\x{:02x}", b)),
        }
    }
    out
}

fn push_skipped(skipped: &mut Vec<String>, text: &str) {
    if skipped.len() >= 200 {
        return;
    }
    let t = text.trim();
    if t.is_empty() {
        return;
    }
    let one_line: String = t
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let short: String = one_line.chars().take(80).collect();
    skipped.push(short);
}

fn add_action(
    actions: &mut Vec<(String, Vec<String>)>,
    own: &mut Vec<(String, What)>,
    id: &str,
    key_text: String,
) {
    remove_key_everywhere(actions, &key_text);
    own.retain(|(k, _)| k != &key_text);
    if let Some((_, keys)) = actions.iter_mut().find(|(a, _)| a == id) {
        if !keys.contains(&key_text) {
            keys.push(key_text);
        }
    } else {
        actions.push((id.to_string(), vec![key_text]));
    }
}

fn remove_key_everywhere(actions: &mut Vec<(String, Vec<String>)>, key_text: &str) {
    for (_, keys) in actions.iter_mut() {
        keys.retain(|k| k != key_text);
    }
    actions.retain(|(_, keys)| !keys.is_empty());
}

fn add_own(
    actions: &mut Vec<(String, Vec<String>)>,
    own: &mut Vec<(String, What)>,
    key_text: String,
    what: What,
) {
    remove_key_everywhere(actions, &key_text);
    own.retain(|(k, _)| k != &key_text);
    own.push((key_text, what));
}

fn key_text_from_parts(mods: &[String], key: &str, prefix: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for m in mods {
        parts.push(m.clone());
    }
    parts.push(key.to_string());
    let mut text = parts.join("+");
    if prefix {
        text = format!("Prefix {}", text);
    }
    let parsed = parse_key(&text).ok()?;
    Some(parsed.text("Prefix", crate::os::is_mac()))
}

fn key_text_for(key: &Key, id: &str) -> String {
    let mut t = key.text("Prefix", crate::os::is_mac());
    if id == "zoom-in" && key.key == "=" {
        if let Some(stripped) = t.strip_suffix('=') {
            t = format!("{}+", stripped);
        }
    }
    t
}

fn check_send(bytes: &[u8]) -> bool {
    parse_send(&encode_send(bytes)).is_ok()
}

fn key_is_ctrl_c_alone(key: &Key) -> bool {
    key.ctrl && !key.shift && !key.alt && !key.cmd && key.key == "c"
}

fn key_is_arrow(key: &Key) -> bool {
    matches!(key.key.as_str(), "left" | "right" | "up" | "down")
}

fn decode_kitty_text(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'e' | b'E' => {
                    out.push(27);
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'x' => {
                    if i + 3 < bytes.len() {
                        let hi = hex_val(bytes[i + 2]);
                        let lo = hex_val(bytes[i + 3]);
                        if let (Some(h), Some(l)) = (hi, lo) {
                            out.push((h << 4) | l);
                            i += 4;
                            continue;
                        }
                    }
                    out.push(b'\\');
                    i += 1;
                }
                _ => {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn kitty_key_name(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    if n.starts_with("kp_") {
        return None;
    }
    let mapped = match n.as_str() {
        "escape" => "esc",
        "return" => "enter",
        "enter" => "enter",
        "page_up" => "pageup",
        "page_down" => "pagedown",
        "left" => "left",
        "right" => "right",
        "up" => "up",
        "down" => "down",
        "home" => "home",
        "end" => "end",
        "insert" => "insert",
        "delete" => "delete",
        "backspace" => "backspace",
        "space" => "space",
        "tab" => "tab",
        "equal" => "equal",
        "minus" => "minus",
        "plus" => "plus",
        "slash" => "slash",
        "comma" => "comma",
        "period" => "period",
        "left_bracket" => "[",
        "right_bracket" => "]",
        "backslash" => "backslash",
        "grave" => "grave",
        "apostrophe" => "'",
        "quote" => "'",
        _ => {
            if n.len() == 1 {
                n.as_str()
            } else if n.starts_with('f') && n[1..].parse::<u8>().is_ok() {
                n.as_str()
            } else {
                return None;
            }
        }
    };
    Some(mapped.to_string())
}

fn kitty_modifier(m: &str) -> Option<&'static str> {
    match m.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some("ctrl"),
        "shift" => Some("shift"),
        "alt" | "opt" | "option" => Some("alt"),
        "super" | "cmd" | "command" | "meta" | "win" => Some("cmd"),
        _ => None,
    }
}

fn kitty_key(key: &str, kitty_mod: &str) -> Option<Key> {
    if key.contains('>') {
        return None;
    }
    let replaced: String = key
        .split('+')
        .map(|p| {
            if p.eq_ignore_ascii_case("kitty_mod") {
                kitty_mod
            } else {
                p
            }
        })
        .collect::<Vec<_>>()
        .join("+");
    let parts: Vec<&str> = replaced.split('+').collect();
    if parts.is_empty() {
        return None;
    }
    let mut mods = Vec::new();
    for p in &parts[..parts.len() - 1] {
        if p.is_empty() {
            continue;
        }
        mods.push(kitty_modifier(p)?.to_string());
    }
    let last = parts[parts.len() - 1];
    let name = if last.is_empty() {
        "+".to_string()
    } else {
        kitty_key_name(last)?
    };
    let text = key_text_from_parts(&mods, &name, false)?;
    parse_key(&text).ok()
}

fn kitty_action(action: &str, args: &[&str], key: &Key) -> Option<String> {
    match action {
        "new_tab" | "new_tab_with_cwd" => Some("new-tab".to_string()),
        "new_os_window" => Some("new-window".to_string()),
        "close_window" | "close_tab" => Some("close-pane".to_string()),
        "new_window" | "new_window_with_cwd" | "launch_split_vertical" => {
            Some("split-right".to_string())
        }
        "launch" => {
            let mut loc = None;
            for a in args {
                if *a == "--location=vsplit" {
                    loc = Some("split-right");
                } else if *a == "--location=hsplit" {
                    loc = Some("split-down");
                } else if a.starts_with("--") {
                    continue;
                } else {
                    return None;
                }
            }
            loc.map(|s| s.to_string())
        }
        "next_window" => Some("next-pane".to_string()),
        "previous_window" => Some("prev-pane".to_string()),
        "neighboring_window" => {
            if !key_is_arrow(key) {
                return None;
            }
            match args.first().copied() {
                Some("right") | Some("down") => Some("next-pane".to_string()),
                Some("left") | Some("up") => Some("prev-pane".to_string()),
                _ => None,
            }
        }
        "next_tab" => Some("next-tab".to_string()),
        "previous_tab" => Some("prev-tab".to_string()),
        "copy_to_clipboard" | "copy_or_interrupt" => {
            if key_is_ctrl_c_alone(key) {
                None
            } else {
                Some("copy".to_string())
            }
        }
        "paste_from_clipboard" | "paste" => Some("paste".to_string()),
        "change_font_size" => {
            if args.len() < 2 {
                return None;
            }
            if args[0] != "all" && args[0] != "current" {
                return None;
            }
            let v = args[1];
            if v == "0" {
                Some("zoom-reset".to_string())
            } else if v.starts_with('+') {
                Some("zoom-in".to_string())
            } else if v.starts_with('-') {
                Some("zoom-out".to_string())
            } else {
                None
            }
        }
        "toggle_fullscreen" => Some("fullscreen".to_string()),
        "show_scrollback" | "search_scrollback" => Some("find".to_string()),
        "edit_config_file" => Some("settings".to_string()),
        "quit" => Some("quit".to_string()),
        "scroll_to_prompt" => match args.first().copied() {
            Some("-1") => Some("cmd-prev".to_string()),
            Some("1") => Some("cmd-next".to_string()),
            _ => None,
        },
        "open_url_with_hints" => Some("grab".to_string()),
        "kitten" => {
            if args.first().copied() == Some("hints") {
                Some("grab".to_string())
            } else {
                None
            }
        }
        "kitty_shell" | "command_palette" => Some("palette".to_string()),
        _ => None,
    }
}

pub fn kitty(text: &str) -> Imported {
    let mut out = Imported::default();
    let mut kitty_mod = "ctrl+shift".to_string();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut parts = t.split_whitespace();
        if parts.next() == Some("kitty_mod") {
            if let Some(v) = parts.next() {
                kitty_mod = v.to_string();
            }
        }
    }
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let mut parts = t.split_whitespace();
        if parts.next() != Some("map") {
            continue;
        }
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }
        if rest[0].starts_with("--") {
            push_skipped(&mut out.skipped, t.trim_start_matches("map").trim());
            continue;
        }
        if rest.len() < 2 {
            continue;
        }
        let key_raw = rest[0];
        let action = rest[1];
        let args = &rest[2..];
        let skip_text = if action == "send_text" {
            format!("{} {}", key_raw, action)
        } else {
            format!("{} {}", key_raw, rest[1..].join(" "))
        };
        let key = match kitty_key(key_raw, &kitty_mod) {
            Some(k) => k,
            None => {
                push_skipped(&mut out.skipped, &skip_text);
                continue;
            }
        };
        if action == "send_text" {
            if args.is_empty() {
                push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                continue;
            }
            let mode = args[0];
            let mode_ok = mode
                .split(',')
                .all(|m| matches!(m, "all" | "normal" | "application" | "kitty"));
            if !mode_ok {
                push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                continue;
            }
            let text_part = args[1..].join(" ");
            let bytes = decode_kitty_text(&text_part);
            if bytes.is_empty() {
                push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                continue;
            }
            let what = if bytes.first() == Some(&27) {
                if !check_send(&bytes) {
                    push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                    continue;
                }
                What::Send(bytes)
            } else {
                let mut cleaned = bytes;
                cleaned.retain(|&b| b != b'\n' && b != b'\r');
                if cleaned.is_empty() {
                    push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                    continue;
                }
                let s = String::from_utf8_lossy(&cleaned).to_string();
                let s = clean_text(&s);
                if s.is_empty() {
                    push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                    continue;
                }
                What::Text(s)
            };
            if fit("own", &key).is_err() {
                push_skipped(&mut out.skipped, &format!("{} send_text", key_raw));
                continue;
            }
            let kt = key.text("Prefix", crate::os::is_mac());
            add_own(&mut out.actions, &mut out.own, kt, what);
            continue;
        }
        let id = match kitty_action(action, args, &key) {
            Some(id) => id,
            None => {
                push_skipped(&mut out.skipped, &skip_text);
                continue;
            }
        };
        if fit(&id, &key).is_err() {
            push_skipped(&mut out.skipped, &skip_text);
            continue;
        }
        let kt = key_text_for(&key, &id);
        add_action(&mut out.actions, &mut out.own, &id, kt);
    }
    out
}

fn ghostty_key_name(name: &str) -> Option<String> {
    let n = name.to_ascii_lowercase();
    let n = n.strip_prefix("physical:").unwrap_or(&n);
    let mapped = match n {
        "escape" => "esc",
        "return" => "enter",
        "enter" => "enter",
        "page_up" => "pageup",
        "page_down" => "pagedown",
        "left" => "left",
        "right" => "right",
        "up" => "up",
        "down" => "down",
        "home" => "home",
        "end" => "end",
        "insert" => "insert",
        "delete" => "delete",
        "backspace" => "backspace",
        "space" => "space",
        "tab" => "tab",
        "equal" => "equal",
        "minus" => "minus",
        "plus" => "plus",
        "slash" => "slash",
        "comma" => "comma",
        "period" => "period",
        "bracket_left" => "[",
        "bracket_right" => "]",
        "backslash" => "backslash",
        "grave" => "grave",
        "apostrophe" => "'",
        "quote" => "'",
        "arrow_left" => "left",
        "arrow_right" => "right",
        "arrow_up" => "up",
        "arrow_down" => "down",
        "digit_1" => "1",
        "digit_2" => "2",
        "digit_3" => "3",
        "digit_4" => "4",
        "digit_5" => "5",
        "digit_6" => "6",
        "digit_7" => "7",
        "digit_8" => "8",
        "digit_9" => "9",
        "digit_0" => "0",
        "one" => "1",
        "two" => "2",
        "three" => "3",
        "four" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "zero" => "0",
        _ => {
            if n.len() == 1 {
                n
            } else if n.starts_with('f') && n[1..].parse::<u8>().is_ok() {
                n
            } else if let Some(rest) = n.strip_prefix("key_") {
                if rest.len() == 1 {
                    rest
                } else {
                    return None;
                }
            } else {
                return None;
            }
        }
    };
    Some(mapped.to_string())
}

fn ghostty_key(trigger: &str) -> Option<Key> {
    if trigger.contains('>') {
        return None;
    }
    let mut t = trigger.trim();
    for p in ["unconsumed:", "performable:", "all:"] {
        if let Some(rest) = t.strip_prefix(p) {
            t = rest;
        }
    }
    if t.starts_with("global:") {
        return None;
    }
    let parts: Vec<&str> = t.split('+').collect();
    if parts.is_empty() {
        return None;
    }
    let mut mods = Vec::new();
    for p in &parts[..parts.len() - 1] {
        if p.is_empty() {
            continue;
        }
        mods.push(kitty_modifier(p)?.to_string());
    }
    let last = parts[parts.len() - 1];
    let name = if last.is_empty() {
        "+".to_string()
    } else {
        ghostty_key_name(last)?
    };
    let text = key_text_from_parts(&mods, &name, false)?;
    parse_key(&text).ok()
}

fn ghostty_action(action: &str, arg: Option<&str>, key: &Key) -> Option<String> {
    match action {
        "new_tab" => Some("new-tab".to_string()),
        "new_window" => Some("new-window".to_string()),
        "close_surface" | "close_tab" => Some("close-pane".to_string()),
        "new_split" => match arg {
            Some("right") | Some("auto") | Some("left") => Some("split-right".to_string()),
            Some("down") | Some("up") => Some("split-down".to_string()),
            _ => None,
        },
        "goto_split" => match arg {
            Some("next") => Some("next-pane".to_string()),
            Some("previous") => Some("prev-pane".to_string()),
            Some("right") | Some("down") => {
                if key_is_arrow(key) {
                    Some("next-pane".to_string())
                } else {
                    None
                }
            }
            Some("left") | Some("up") => {
                if key_is_arrow(key) {
                    Some("prev-pane".to_string())
                } else {
                    None
                }
            }
            _ => None,
        },
        "next_tab" => Some("next-tab".to_string()),
        "previous_tab" => Some("prev-tab".to_string()),
        "copy_to_clipboard" => Some("copy".to_string()),
        "paste_from_clipboard" => Some("paste".to_string()),
        "increase_font_size" => Some("zoom-in".to_string()),
        "decrease_font_size" => Some("zoom-out".to_string()),
        "reset_font_size" => Some("zoom-reset".to_string()),
        "toggle_fullscreen" => Some("fullscreen".to_string()),
        "open_config" => Some("settings".to_string()),
        "toggle_command_palette" => Some("palette".to_string()),
        "quit" => Some("quit".to_string()),
        "jump_to_prompt" => match arg {
            Some("-1") => Some("cmd-prev".to_string()),
            Some("1") => Some("cmd-next".to_string()),
            _ => None,
        },
        "select_all" => Some("select-all".to_string()),
        "start_search" | "search" => Some("find".to_string()),
        _ => None,
    }
}

fn ghostty_own(action: &str, arg: Option<&str>) -> Option<What> {
    match action {
        "text" => {
            let raw = arg?;
            let bytes = decode_kitty_text(raw);
            if bytes.is_empty() {
                return None;
            }
            if bytes.first() == Some(&27) {
                if !check_send(&bytes) {
                    return None;
                }
                Some(What::Send(bytes))
            } else {
                let mut cleaned = bytes;
                cleaned.retain(|&b| b != b'\n' && b != b'\r');
                if cleaned.is_empty() {
                    return None;
                }
                let s = clean_text(&String::from_utf8_lossy(&cleaned));
                if s.is_empty() {
                    None
                } else {
                    Some(What::Text(s))
                }
            }
        }
        "esc" => {
            let raw = arg?;
            let mut bytes = vec![27];
            bytes.extend_from_slice(raw.as_bytes());
            if !check_send(&bytes) {
                return None;
            }
            Some(What::Send(bytes))
        }
        "csi" => {
            let raw = arg?;
            let mut bytes = vec![27, b'['];
            bytes.extend_from_slice(raw.as_bytes());
            if !check_send(&bytes) {
                return None;
            }
            Some(What::Send(bytes))
        }
        _ => None,
    }
}

pub fn ghostty(text: &str) -> Imported {
    let mut out = Imported::default();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let rest = match t.strip_prefix("keybind") {
            Some(r) => r.trim_start(),
            None => continue,
        };
        let rest = match rest.strip_prefix('=') {
            Some(r) => r.trim(),
            None => continue,
        };
        if rest.is_empty() {
            continue;
        }
        if rest == "clear" {
            push_skipped(&mut out.skipped, rest);
            continue;
        }
        let mut split_at = None;
        let bytes = rest.as_bytes();
        for i in 1..bytes.len() {
            if bytes[i] == b'='
                && bytes.get(i + 1).map_or(false, |b| b.is_ascii_alphabetic())
                && !(bytes[i - 1] == b'+' && (i < 2 || bytes[i - 2] != b'+'))
            {
                split_at = Some(i);
                break;
            }
        }
        let idx = match split_at {
            Some(i) => i,
            None => {
                push_skipped(&mut out.skipped, rest);
                continue;
            }
        };
        let trigger = &rest[..idx];
        let action_part = &rest[idx + 1..];
        if action_part == "unbind" || action_part == "ignore" {
            push_skipped(&mut out.skipped, rest);
            continue;
        }
        let (action, arg) = match action_part.split_once(':') {
            Some((a, b)) => (a, Some(b)),
            None => (action_part, None),
        };
        let key = match ghostty_key(trigger) {
            Some(k) => k,
            None => {
                push_skipped(&mut out.skipped, rest);
                continue;
            }
        };
        let skip_text = if matches!(action, "text" | "esc" | "csi") {
            format!("{} {}", trigger, action)
        } else {
            rest.to_string()
        };
        if matches!(action, "text" | "esc" | "csi") {
            if let Some(what) = ghostty_own(action, arg) {
                if fit("own", &key).is_ok() {
                    let kt = key.text("Prefix", crate::os::is_mac());
                    add_own(&mut out.actions, &mut out.own, kt, what);
                } else {
                    push_skipped(&mut out.skipped, &skip_text);
                }
            } else {
                push_skipped(&mut out.skipped, &skip_text);
            }
            continue;
        }
        let id = match ghostty_action(action, arg, &key) {
            Some(id) => id,
            None => {
                push_skipped(&mut out.skipped, &skip_text);
                continue;
            }
        };
        if fit(&id, &key).is_err() {
            push_skipped(&mut out.skipped, &skip_text);
            continue;
        }
        let kt = key_text_for(&key, &id);
        add_action(&mut out.actions, &mut out.own, &id, kt);
    }
    out
}

fn strip_lua_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == q {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            out.push(c);
        } else if c == '-' && chars.peek() == Some(&'-') {
            chars.next();
            while let Some(n) = chars.next() {
                if n == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn wezterm_key_name(name: &str) -> Option<String> {
    let n = name.trim();
    let n = n.strip_prefix("phys:").unwrap_or(n);
    let n = n.strip_prefix("mapped:").unwrap_or(n);
    let lower = n.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "enter" => "enter",
        "tab" => "tab",
        "escape" => "esc",
        "space" => "space",
        "leftarrow" => "left",
        "rightarrow" => "right",
        "uparrow" => "up",
        "downarrow" => "down",
        "pageup" => "pageup",
        "pagedown" => "pagedown",
        "home" => "home",
        "end" => "end",
        "backspace" => "backspace",
        "delete" => "delete",
        "insert" => "insert",
        _ => {
            if lower.len() == 1 {
                lower.as_str()
            } else if lower.starts_with('f') && lower[1..].parse::<u8>().is_ok() {
                lower.as_str()
            } else {
                return None;
            }
        }
    };
    Some(mapped.to_string())
}

fn wezterm_mods(mods: &str) -> Option<(Vec<String>, bool)> {
    let mut out = Vec::new();
    let mut leader = false;
    for part in mods.split('|') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" => out.push("ctrl".to_string()),
            "shift" => out.push("shift".to_string()),
            "alt" | "opt" | "option" => out.push("alt".to_string()),
            "meta" | "super" | "cmd" | "win" => out.push("cmd".to_string()),
            "leader" => leader = true,
            "" => {}
            _ => return None,
        }
    }
    Some((out, leader))
}

fn wezterm_key(key: &str, mods: &str) -> Option<Key> {
    let (mut m, leader) = wezterm_mods(mods)?;
    let decoded = decode_lua_string(key);
    let key_str = String::from_utf8_lossy(&decoded).to_string();
    let mut name = wezterm_key_name(&key_str)?;
    if key_str.chars().count() == 1
        && key_str.chars().next().map_or(false, |c| c.is_ascii_uppercase())
    {
        if !m.iter().any(|x| x == "shift") {
            m.push("shift".to_string());
        }
        name = name.to_ascii_lowercase();
    }
    let text = key_text_from_parts(&m, &name, leader)?;
    parse_key(&text).ok()
}

fn wezterm_action_word(action: &str) -> Option<String> {
    let s = action.trim();
    let s = s.strip_prefix("wezterm.action.").unwrap_or(s);
    let s = s.strip_prefix("act.").unwrap_or(s);
    let s = s.strip_prefix("wezterm.action").unwrap_or(s);
    let s = s.strip_prefix("act").unwrap_or(s);
    let s = s.trim_start_matches('{').trim();
    let s = s.trim_start_matches('[').trim();
    let word: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if word.is_empty() {
        None
    } else {
        Some(word)
    }
}

fn wezterm_action(action: &str, key: &Key) -> Option<String> {
    let word = wezterm_action_word(action)?;
    match word.as_str() {
        "SpawnTab" => Some("new-tab".to_string()),
        "SpawnWindow" => Some("new-window".to_string()),
        "CloseCurrentPane" | "CloseCurrentTab" => Some("close-pane".to_string()),
        "SplitHorizontal" => Some("split-right".to_string()),
        "SplitVertical" => Some("split-down".to_string()),
        "SplitPane" => {
            if action.contains("'Right'") || action.contains("\"Right\"") {
                Some("split-right".to_string())
            } else if action.contains("'Down'") || action.contains("\"Down\"") {
                Some("split-down".to_string())
            } else {
                None
            }
        }
        "ActivatePaneDirection" => {
            if action.contains("'Next'") || action.contains("\"Next\"") {
                Some("next-pane".to_string())
            } else if action.contains("'Prev'") || action.contains("\"Prev\"") {
                Some("prev-pane".to_string())
            } else if key_is_arrow(key) {
                if action.contains("'Right'") || action.contains("\"Right\"")
                    || action.contains("'Down'") || action.contains("\"Down\"")
                {
                    Some("next-pane".to_string())
                } else if action.contains("'Left'") || action.contains("\"Left\"")
                    || action.contains("'Up'") || action.contains("\"Up\"")
                {
                    Some("prev-pane".to_string())
                } else {
                    None
                }
            } else {
                None
            }
        }
        "ActivateTabRelative" => {
            if action.contains("(1)") {
                Some("next-tab".to_string())
            } else if action.contains("(-1)") {
                Some("prev-tab".to_string())
            } else {
                None
            }
        }
        "CopyTo" => Some("copy".to_string()),
        "PasteFrom" => Some("paste".to_string()),
        "IncreaseFontSize" => Some("zoom-in".to_string()),
        "DecreaseFontSize" => Some("zoom-out".to_string()),
        "ResetFontSize" => Some("zoom-reset".to_string()),
        "ToggleFullScreen" => Some("fullscreen".to_string()),
        "ActivateCommandPalette" => Some("palette".to_string()),
        "Search" => Some("find".to_string()),
        "QuickSelect" => Some("grab".to_string()),
        "QuitApplication" => Some("quit".to_string()),
        "ScrollToPrompt" => {
            if action.contains("(-1)") {
                Some("cmd-prev".to_string())
            } else if action.contains("(1)") {
                Some("cmd-next".to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn decode_lua_string(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'x' => {
                    if i + 3 < bytes.len() {
                        let hi = hex_val(bytes[i + 2]);
                        let lo = hex_val(bytes[i + 3]);
                        if let (Some(h), Some(l)) = (hi, lo) {
                            out.push((h << 4) | l);
                            i += 4;
                            continue;
                        }
                    }
                    out.push(b'\\');
                    i += 1;
                }
                b'u' => {
                    if i + 2 < bytes.len() && bytes[i + 2] == b'{' {
                        if let Some(end) = s[i + 3..].find('}') {
                            let hex = &s[i + 3..i + 3 + end];
                            if let Ok(v) = u32::from_str_radix(hex, 16) {
                                if let Some(c) = char::from_u32(v) {
                                    let mut buf = [0u8; 4];
                                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                                    i += 4 + end;
                                    continue;
                                }
                            }
                        }
                    }
                    out.push(b'\\');
                    i += 1;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'0'..=b'9' => {
                    let mut j = i + 1;
                    let mut val = 0u32;
                    let mut count = 0;
                    while j < bytes.len() && bytes[j].is_ascii_digit() && count < 3 {
                        val = val * 10 + (bytes[j] - b'0') as u32;
                        j += 1;
                        count += 1;
                    }
                    if val <= 255 {
                        out.push(val as u8);
                        i = j;
                        continue;
                    }
                    out.push(b'\\');
                    i += 1;
                }
                _ => {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn wezterm_own(action: &str) -> Option<What> {
    let word = wezterm_action_word(action)?;
    if word != "SendString" {
        return None;
    }
    let start = action.find('\'').or_else(|| action.find('"'))?;
    let quote = action.as_bytes()[start] as char;
    let rest = &action[start + 1..];
    let mut end = None;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            end = Some(i);
            break;
        }
    }
    let end = end?;
    let raw = &rest[..end];
    let bytes = decode_lua_string(raw);
    if bytes.is_empty() {
        return None;
    }
    if bytes.first() == Some(&27) {
        if !check_send(&bytes) {
            return None;
        }
        Some(What::Send(bytes))
    } else {
        let mut cleaned = bytes;
        cleaned.retain(|&b| b != b'\n' && b != b'\r');
        if cleaned.is_empty() {
            return None;
        }
        let s = clean_text(&String::from_utf8_lossy(&cleaned));
        if s.is_empty() {
            None
        } else {
            Some(What::Text(s))
        }
    }
}

fn find_tables(text: &str) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(usize, String, Option<String>)> = Vec::new();
    let bytes = text.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() && out.len() < 2000 {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
        } else if b == b'\'' || b == b'"' {
            quote = Some(b);
        } else if b == b'{' {
            stack.push(i);
        } else if b == b'}' {
            if let Some(start) = stack.pop() {
                let end = i + 1;
                if end - start <= 4000 {
                    if let Ok(s) = std::str::from_utf8(&bytes[start..end]) {
                        let word = word_before(&bytes, start);
                        out.push((start, s.to_string(), word));
                    }
                }
            }
        }
        i += 1;
    }
    out.sort_by_key(|(start, _, _)| *start);
    out.into_iter().map(|(_, s, w)| (s, w)).collect()
}

fn word_before(bytes: &[u8], start: usize) -> Option<String> {
    let mut j = start;
    while j > 0 && bytes[j - 1].is_ascii_whitespace() {
        j -= 1;
    }
    if j == 0 || bytes[j - 1] != b'=' {
        return None;
    }
    j -= 1;
    while j > 0 && bytes[j - 1].is_ascii_whitespace() {
        j -= 1;
    }
    let end = j;
    while j > 0 && (bytes[j - 1].is_ascii_alphanumeric() || bytes[j - 1] == b'_') {
        j -= 1;
    }
    if j == end {
        return None;
    }
    std::str::from_utf8(&bytes[j..end]).ok().map(|s| s.to_string())
}

fn field_string(table: &str, name: &str) -> Option<String> {
    let bytes = table.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' || b == b'[' || b == b'(' {
            depth += 1;
            i += 1;
            continue;
        }
        if b == b'}' || b == b']' || b == b')' {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if depth == 1 && (b.is_ascii_alphabetic() || b == b'_') {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &table[start..i];
            if word == name {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'\'' || bytes[j] == b'"') {
                        let q = bytes[j];
                        let s = j + 1;
                        let mut k = s;
                        let mut esc2 = false;
                        while k < bytes.len() {
                            if esc2 {
                                esc2 = false;
                            } else if bytes[k] == b'\\' {
                                esc2 = true;
                            } else if bytes[k] == q {
                                return Some(table[s..k].to_string());
                            }
                            k += 1;
                        }
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    None
}

fn field_action(table: &str) -> Option<String> {
    let bytes = table.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' || b == b'[' || b == b'(' {
            depth += 1;
            i += 1;
            continue;
        }
        if b == b'}' || b == b']' || b == b')' {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if depth == 1 && (b.is_ascii_alphabetic() || b == b'_') {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &table[start..i];
            if word == "action" {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let mut d = 0usize;
                    let mut q2: Option<u8> = None;
                    let mut esc2 = false;
                    let mut k = j;
                    while k < bytes.len() {
                        let bb = bytes[k];
                        if let Some(q) = q2 {
                            if esc2 {
                                esc2 = false;
                            } else if bb == b'\\' {
                                esc2 = true;
                            } else if bb == q {
                                q2 = None;
                            }
                        } else if bb == b'\'' || bb == b'"' {
                            q2 = Some(bb);
                        } else if bb == b'{' || bb == b'[' || bb == b'(' {
                            d += 1;
                        } else if bb == b'}' || bb == b']' || bb == b')' {
                            if d == 0 {
                                break;
                            }
                            d -= 1;
                        } else if bb == b',' && d == 0 {
                            break;
                        }
                        k += 1;
                    }
                    return Some(table[j..k].trim().to_string());
                }
            }
            continue;
        }
        i += 1;
    }
    None
}

pub fn wezterm(text: &str) -> Imported {
    let mut out = Imported::default();
    let clean = strip_lua_comments(text);
    for (table, word) in find_tables(&clean) {
        let key = match field_string(&table, "key") {
            Some(k) => k,
            None => continue,
        };
        let mods = field_string(&table, "mods").unwrap_or_default();
        if let Some(action) = field_action(&table) {
            let parsed_key = match wezterm_key(&key, &mods) {
                Some(k) => k,
                None => {
                    push_skipped(&mut out.skipped, &format!("{} {}", key, action));
                    continue;
                }
            };
            let skip_text = if wezterm_action_word(&action).as_deref() == Some("SendString") {
                format!("{} SendString", key)
            } else {
                format!("{} {}", key, action)
            };
            if let Some(what) = wezterm_own(&action) {
                if fit("own", &parsed_key).is_ok() {
                    let kt = parsed_key.text("Prefix", crate::os::is_mac());
                    add_own(&mut out.actions, &mut out.own, kt, what);
                } else {
                    push_skipped(&mut out.skipped, &skip_text);
                }
                continue;
            }
            let id = match wezterm_action(&action, &parsed_key) {
                Some(id) => id,
                None => {
                    push_skipped(&mut out.skipped, &skip_text);
                    continue;
                }
            };
            if fit(&id, &parsed_key).is_err() {
                push_skipped(&mut out.skipped, &skip_text);
                continue;
            }
            let kt = key_text_for(&parsed_key, &id);
            add_action(&mut out.actions, &mut out.own, &id, kt);
        } else if word.as_deref() == Some("leader") {
            if let Some(k) = wezterm_key(&key, &mods) {
                let kt = k.text("Prefix", crate::os::is_mac());
                add_action(&mut out.actions, &mut out.own, "key_prefix", kt);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::userkeys::parse_send;
    use serde_json::json;

    #[test]
    fn kitty_basic() {
        let cfg = r#"
# comment
kitty_mod ctrl+shift
map ctrl+shift+t new_tab
map ctrl+shift+w close_tab
map ctrl+shift+enter new_window
map ctrl+shift+right neighboring_window right
map ctrl+shift+equal change_font_size all +1
map ctrl+shift+minus change_font_size all -1
map ctrl+shift+0 change_font_size all 0
map ctrl+shift+f5 launch --location=vsplit
map ctrl+shift+f6 launch --location=hsplit --cwd=/tmp
map ctrl+shift+f7 launch vim
map ctrl+shift+f8 no_op
map ctrl+shift+f9 send_text all hello world
map ctrl+shift+f10 send_text all \e[13;2u
map ctrl+shift+f11 send_text all \r
"#;
        let imp = kitty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Ctrl+Shift+T".to_string())));
        assert!(imp.actions.iter().any(|(id, _)| id == "close-pane"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-right"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-down"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-in"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-out"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-reset"));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Text(t) if t == "hello world")));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Send(b) if b == &vec![27, b'[', b'1', b'3', b';', b'2', b'u'])));
        assert!(imp.skipped.iter().any(|s| s.contains("launch vim")));
        assert!(imp.skipped.iter().any(|s| s.contains("no_op")));
        assert!(imp.skipped.iter().any(|s| s.contains("send_text")));
    }

    #[test]
    fn kitty_mod_after_use() {
        let cfg = "map kitty_mod+t new_tab\nkitty_mod alt+shift\n";
        let imp = kitty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Alt+Shift+T".to_string())));
    }

    #[test]
    fn kitty_ctrl_c_copy_skipped() {
        let cfg = "map ctrl+c copy_or_interrupt\nmap ctrl+shift+c copy_to_clipboard\n";
        let imp = kitty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "copy" && keys.contains(&"Ctrl+Shift+C".to_string())));
        assert!(!imp.actions.iter().any(|(id, keys)| id == "copy" && keys.contains(&"Ctrl+C".to_string())));
    }

    #[test]
    fn kitty_last_wins() {
        let cfg = "map ctrl+t new_tab\nmap ctrl+t close_tab\n";
        let imp = kitty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "close-pane" && keys.contains(&"Ctrl+T".to_string())));
        assert!(!imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Ctrl+T".to_string())));
    }

    #[test]
    fn ghostty_basic() {
        let cfg = r#"
# comment
keybind = ctrl+shift+t=new_tab
keybind = ctrl+shift+w=close_tab
keybind = ctrl+shift+enter=new_window
keybind = ctrl+shift+right=goto_split:right
keybind = ctrl+shift+equal=increase_font_size:1
keybind = ctrl+shift+minus=decrease_font_size:1
keybind = ctrl+shift+0=reset_font_size
keybind = ctrl+shift+f5=new_split:right
keybind = ctrl+shift+f6=new_split:down
keybind = ctrl+shift+f7=text:hello
keybind = ctrl+shift+f8=esc:A
keybind = ctrl+shift+f9=csi:1;2u
keybind = ctrl+shift+f10=unbind
keybind = ctrl+shift+f11=ignore
keybind = clear
"#;
        let imp = ghostty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Ctrl+Shift+T".to_string())));
        assert!(imp.actions.iter().any(|(id, _)| id == "close-pane"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-right"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-down"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-in"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-out"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-reset"));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Text(t) if t == "hello")));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Send(b) if b == &vec![27, b'A'])));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Send(b) if b == &vec![27, b'[', b'1', b';', b'2', b'u'])));
        assert!(imp.skipped.iter().any(|s| s.contains("unbind")));
        assert!(imp.skipped.iter().any(|s| s.contains("ignore")));
        assert!(imp.skipped.iter().any(|s| s.contains("clear")));
    }

    #[test]
    fn ghostty_equal_key() {
        let cfg = "keybind = ctrl+==increase_font_size:1\n";
        let imp = ghostty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "zoom-in" && keys.contains(&"Ctrl++".to_string())));
    }

    #[test]
    fn kitty_plus_key() {
        let cfg = "map ctrl++ change_font_size all +1\n";
        let imp = kitty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "zoom-in" && keys.contains(&"Ctrl++".to_string())));
    }

    #[test]
    fn ghostty_plus_key() {
        let cfg = "keybind = ctrl++=increase_font_size:1\n";
        let imp = ghostty(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "zoom-in" && keys.contains(&"Ctrl++".to_string())));
    }

    #[test]
    fn wezterm_real_config() {
        let cfg = r#"
local wezterm = require 'wezterm'
local act = wezterm.action
local config = {}
config.leader = { key = 'a', mods = 'CTRL', timeout_milliseconds = 1000 }
config.keys = {
  { key = 't', mods = 'CTRL|SHIFT', action = act.SpawnTab 'CurrentPaneDomain' },
  { key = 'w', mods = 'CTRL|SHIFT', action = act.CloseCurrentTab { confirm = true } },
  { key = 'd', mods = 'LEADER', action = act.SplitVertical { domain = 'CurrentPaneDomain' } },
  { key = 'e', mods = 'LEADER|SHIFT', action = act.SplitHorizontal { domain = 'CurrentPaneDomain' } },
  { key = 'q', mods = 'CTRL|SHIFT', action = act.QuitApplication },
}
return config
"#;
        let imp = wezterm(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Ctrl+Shift+T".to_string())));
        assert!(imp.actions.iter().any(|(id, keys)| id == "close-pane" && keys.contains(&"Ctrl+Shift+W".to_string())));
        assert!(imp.actions.iter().any(|(id, keys)| id == "split-down" && keys.contains(&"Prefix D".to_string())));
        assert!(imp.actions.iter().any(|(id, keys)| id == "split-right" && keys.contains(&"Prefix Shift+E".to_string())));
        assert!(imp.actions.iter().any(|(id, keys)| id == "quit" && keys.contains(&"Ctrl+Shift+Q".to_string())));
        assert_eq!(imp.prefix(), Some("Ctrl+A".to_string()));
    }

    #[test]
    fn wezterm_send_enter_skipped() {
        let cfg = r#"
return {
  keys = {
    { key = 'F5', mods = 'CTRL', action = wezterm.action.SendString '\x1b\r' },
  },
}
"#;
        let imp = wezterm(cfg);
        assert!(imp.own.is_empty());
        assert!(imp.skipped.iter().any(|s| s.contains("SendString")));
    }

    #[test]
    fn hostile_hex_and_braces() {
        let tamil = "\u{0b95}\u{0b9a}\u{0bcd}";
        let _ = kitty(&format!("map ctrl+shift+f5 send_text all \\xa{}\n", tamil));
        let _ = ghostty(&format!("keybind = ctrl+shift+f5=text:\\xa{}\n", tamil));
        let _ = wezterm(&format!(
            "return {{ keys = {{ {{ key = 'F5', mods = 'CTRL', action = wezterm.action.SendString '\\xa{}' }} }} }}",
            tamil
        ));
        let _ = wezterm("}");
        let _ = wezterm("return { keys = { { key = 'a', mods = 'CTRL', action = act.SendString 'x' } } }");
    }

    #[test]
    fn own_and_action_same_key() {
        let mut imp = Imported::default();
        add_action(&mut imp.actions, &mut imp.own, "new-tab", "Ctrl+T".to_string());
        add_own(&mut imp.actions, &mut imp.own, "Ctrl+T".to_string(), What::Text("x".to_string()));
        assert!(imp.actions.iter().all(|(_, keys)| !keys.contains(&"Ctrl+T".to_string())));
        assert!(imp.own.iter().any(|(k, _)| k == "Ctrl+T"));
        add_action(&mut imp.actions, &mut imp.own, "close-pane", "Ctrl+T".to_string());
        assert!(imp.own.iter().all(|(k, _)| k != "Ctrl+T"));
        assert!(imp.actions.iter().any(|(id, keys)| id == "close-pane" && keys.contains(&"Ctrl+T".to_string())));
    }

    #[test]
    fn wezterm_basic() {
        let cfg = r#"
local wezterm = require 'wezterm'
return {
  keys = {
    { key = 'T', mods = 'CTRL|SHIFT', action = wezterm.action.SpawnTab 'CurrentPaneDomain' },
    { key = 'W', mods = 'CTRL|SHIFT', action = wezterm.action.CloseCurrentTab { confirm = true } },
    { key = 'Enter', mods = 'CTRL|SHIFT', action = wezterm.action.SpawnWindow },
    { key = 'Right', mods = 'CTRL|SHIFT', action = wezterm.action.ActivatePaneDirection 'Right' },
    { key = '=', mods = 'CTRL|SHIFT', action = wezterm.action.IncreaseFontSize },
    { key = '-', mods = 'CTRL|SHIFT', action = wezterm.action.DecreaseFontSize },
    { key = '0', mods = 'CTRL|SHIFT', action = wezterm.action.ResetFontSize },
    { key = 'F5', mods = 'CTRL|SHIFT', action = wezterm.action.SplitHorizontal { domain = 'CurrentPaneDomain' } },
    { key = 'F6', mods = 'CTRL|SHIFT', action = wezterm.action.SplitVertical { domain = 'CurrentPaneDomain' } },
    { key = 'F7', mods = 'CTRL|SHIFT', action = wezterm.action.SendString 'hello' },
    { key = 'F8', mods = 'CTRL|SHIFT', action = wezterm.action.SendString '\x1b[13;2u' },
    { key = 'F9', mods = 'CTRL|SHIFT', action = wezterm.action.DisableDefaultAssignment },
    { key = 'a', mods = 'CTRL', action = wezterm.action.SendString 'x' },
    leader = { key = 'a', mods = 'CTRL' },
  },
}
"#;
        let imp = wezterm(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "new-tab" && keys.contains(&"Ctrl+Shift+T".to_string())));
        assert!(imp.actions.iter().any(|(id, _)| id == "close-pane"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-right"));
        assert!(imp.actions.iter().any(|(id, _)| id == "split-down"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-in"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-out"));
        assert!(imp.actions.iter().any(|(id, _)| id == "zoom-reset"));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Text(t) if t == "hello")));
        assert!(imp.own.iter().any(|(_, w)| matches!(w, What::Send(b) if b == &vec![27, b'[', b'1', b'3', b';', b'2', b'u'])));
        assert_eq!(imp.prefix(), Some("Ctrl+A".to_string()));
        assert!(imp.skipped.iter().any(|s| s.contains("DisableDefaultAssignment")));
    }

    #[test]
    fn wezterm_nested_braces() {
        let cfg = r#"
return {
  keys = {
    { key = 'F5', mods = 'CTRL', action = wezterm.action.SplitPane { direction = 'Right', size = { Percent = 50 } } },
  },
}
"#;
        let imp = wezterm(cfg);
        assert!(imp.actions.iter().any(|(id, keys)| id == "split-right" && keys.contains(&"Ctrl+F5".to_string())));
    }

    #[test]
    fn to_value_round_trip() {
        let mut imp = Imported::default();
        imp.actions.push(("new-tab".to_string(), vec!["Ctrl+T".to_string()]));
        imp.actions.push(("close-pane".to_string(), vec!["Ctrl+W".to_string(), "Ctrl+Q".to_string()]));
        imp.own.push(("Ctrl+Shift+F5".to_string(), What::Send(vec![27, b'[', b'1', b'3', b';', b'2', b'u'])));
        imp.own.push(("Ctrl+Shift+F6".to_string(), What::Text("hello".to_string())));
        let v = imp.to_value().unwrap();
        let obj = v.as_object().unwrap();
        assert_eq!(obj.get("new-tab").unwrap(), &json!("Ctrl+T"));
        assert_eq!(obj.get("close-pane").unwrap(), &json!(["Ctrl+W", "Ctrl+Q"]));
        let own = obj.get("own").unwrap().as_array().unwrap();
        for item in own {
            let key = item.get("key").unwrap().as_str().unwrap();
            assert!(parse_key(key).is_ok());
            if let Some(send) = item.get("send").and_then(|x| x.as_str()) {
                assert_eq!(parse_send(send).unwrap(), vec![27, b'[', b'1', b'3', b';', b'2', b'u']);
            }
        }
    }

    #[test]
    fn empty_and_hostile() {
        assert_eq!(kitty(""), Imported::default());
        assert_eq!(ghostty(""), Imported::default());
        assert_eq!(wezterm(""), Imported::default());
        assert!(kitty("").to_value().is_none());
        let hostile = "{".repeat(20000);
        let _ = wezterm(&hostile);
        let _ = kitty("map\nmap \nkeybind =\nkeybind = =\n");
        let _ = ghostty("keybind = =\nkeybind = ctrl+shift+f5=\n");
        let _ = kitty("map ctrl+shift+t new_tab\nmap \u{0b95}\u{0b9a}\u{0bcd} new_tab\n");
        let _ = ghostty("keybind = \u{1f600}=new_tab\n");
        let _ = wezterm("return { keys = { { key = 'a', mods = 'CTRL', action = wezterm.action.SendString '\\x1b' } } }");
    }

    #[test]
    fn describe_counts() {
        let mut imp = Imported::default();
        imp.actions.push(("new-tab".to_string(), vec!["Ctrl+T".to_string()]));
        imp.actions.push(("close-pane".to_string(), vec!["Ctrl+W".to_string(), "Ctrl+Q".to_string()]));
        imp.own.push(("Ctrl+Shift+F5".to_string(), What::Text("x".to_string())));
        imp.skipped.push("ctrl+shift+f9 launch".to_string());
        assert_eq!(imp.describe(), "3 keys, 1 own entry, 1 skipped");
        assert_eq!(Imported::default().describe(), "");
    }
}
