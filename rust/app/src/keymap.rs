// Port of vaanam/keymap.py: one table of every keyboard shortcut.
// Pure: no GTK, no file access. The table is compiled into the binary.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

thread_local! {
    static USER: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

pub fn set_user(map: HashMap<String, String>) {
    USER.with(|u| *u.borrow_mut() = map);
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Shortcut {
    pub id: String,
    pub group: String,
    pub label: String,
    pub keys: String,
    pub mac_keys: String,
    pub note: String,
}

#[derive(Debug, serde::Deserialize)]
struct Table {
    shortcuts: Vec<Shortcut>,
}

static TABLE: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    TABLE.get_or_init(|| {
        let raw = include_str!("../data/keymap.json");
        match serde_json::from_str::<Table>(raw) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("vaanam-rs: keymap parse failed: {}", e);
                Table {
                    shortcuts: Vec::new(),
                }
            }
        }
    })
}

pub fn is_mac() -> bool {
    crate::os::is_mac()
}

pub fn all() -> &'static [Shortcut] {
    &table().shortcuts
}

pub fn get(id: &str) -> Option<&'static Shortcut> {
    all().iter().find(|s| s.id == id)
}

fn raw_keys(sc: &Shortcut, mac: bool) -> String {
    if let Some(v) = USER.with(|u| u.borrow().get(&sc.id).cloned()) {
        return v;
    }
    if mac && !sc.mac_keys.is_empty() {
        sc.mac_keys.clone()
    } else {
        sc.keys.clone()
    }
}

pub fn default_keys(id: &str, mac: bool) -> String {
    match get(id) {
        Some(sc) => {
            if mac && !sc.mac_keys.is_empty() {
                sc.mac_keys.clone()
            } else {
                sc.keys.clone()
            }
        }
        None => String::new(),
    }
}

pub fn rows(mac: bool) -> Vec<crate::userkeys::Row> {
    all().iter()
        .map(|sc| crate::userkeys::Row {
            id: sc.id.clone(),
            label: sc.label.clone(),
            keys: default_keys(&sc.id, mac),
        })
        .collect()
}

pub fn keys_for(id: &str, mac: bool) -> String {
    match get(id) {
        Some(sc) => raw_keys(sc, mac),
        None => String::new(),
    }
}

pub fn first_key(id: &str, mac: bool) -> String {
    let k = keys_for(id, mac);
    if k.is_empty() {
        return String::new();
    }
    k.split(" or ").next().unwrap_or("").to_string()
}

const MODS: &[&str] = &["Ctrl", "Shift", "Alt", "Cmd", "Super", "Meta"];
const MAC_MOD: &[(&str, &str)] = &[
    ("Cmd", "\u{2318}"),
    ("Shift", "\u{21e7}"),
    ("Ctrl", "\u{2303}"),
    ("Alt", "\u{2325}"),
];
const MAC_KEY: &[(&str, &str)] = &[
    ("Esc", "esc"),
    ("Backspace", "\u{232b}"),
    ("Delete", "\u{2326}"),
    ("Tab", "\u{21e5}"),
    ("Right", "\u{2192}"),
    ("Left", "\u{2190}"),
    ("Up", "\u{2191}"),
    ("Down", "\u{2193}"),
    ("PageUp", "\u{21de}"),
    ("PageDown", "\u{21df}"),
    ("Home", "\u{2196}"),
    ("End", "\u{2198}"),
    ("Space", "Space"),
    ("Enter", "\u{21a9}"),
    ("Click", "Click"),
];
const MAC_ORDER: &[&str] = &["Ctrl", "Alt", "Shift", "Cmd"];

fn split_alt(alt: &str) -> Vec<String> {
    let mut mods: Vec<String> = Vec::new();
    let mut rest = alt.to_string();
    loop {
        let mut matched = false;
        for m in MODS {
            let prefix = format!("{}+", m);
            if rest.starts_with(&prefix) {
                mods.push((*m).to_string());
                rest = rest[prefix.len()..].to_string();
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    mods.push(rest);
    mods
}

fn mac_mod(m: &str) -> &str {
    for (k, v) in MAC_MOD {
        if *k == m {
            return v;
        }
    }
    m
}

fn mac_key(k: &str) -> &str {
    for (a, b) in MAC_KEY {
        if *a == k {
            return b;
        }
    }
    k
}

fn has_mac_mod(mods: &[String], m: &str) -> bool {
    if mods.iter().any(|x| x == m) {
        return true;
    }
    m == "Cmd" && mods.iter().any(|x| x == "Super" || x == "Meta")
}

fn pretty_single(alt: &str) -> String {
    let tokens = split_alt(alt);
    if tokens.is_empty() {
        return String::new();
    }
    let key = tokens[tokens.len() - 1].clone();
    let mods = &tokens[..tokens.len() - 1];
    let mut out = String::new();
    for m in MAC_ORDER {
        if has_mac_mod(mods, m) {
            out.push_str(mac_mod(m));
        }
    }
    out.push_str(mac_key(&key));
    out
}

fn pretty_alt(alt: &str, mac: bool) -> String {
    if !mac {
        return alt.to_string();
    }
    alt.split_whitespace()
        .map(pretty_single)
        .collect::<Vec<String>>()
        .join(" ")
}

pub fn pretty(keys: &str, mac: bool) -> String {
    if keys.is_empty() {
        return String::new();
    }
    keys.split(" or ")
        .map(|a| pretty_alt(a, mac))
        .collect::<Vec<String>>()
        .join(" or ")
}

pub fn caps(keys: &str, mac: bool) -> Vec<Vec<String>> {
    if keys.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::new();
    for alt in keys.split(" or ") {
        let mut row: Vec<String> = Vec::new();
        for part in alt.split_whitespace() {
            let tokens = split_alt(part);
            if mac {
                if tokens.is_empty() {
                    continue;
                }
                let key = tokens[tokens.len() - 1].clone();
                let mods = &tokens[..tokens.len() - 1];
                for m in MAC_ORDER {
                    if has_mac_mod(mods, m) {
                        row.push(mac_mod(m).to_string());
                    }
                }
                row.push(mac_key(&key).to_string());
            } else {
                row.extend(tokens);
            }
        }
        result.push(row);
    }
    result
}

pub fn search(
    query: &str,
    mac: bool,
    supported: &dyn Fn(&str) -> bool,
) -> Vec<&'static Shortcut> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut found = Vec::new();
    for sc in all() {
        if !supported(&sc.id) {
            continue;
        }
        if sc.id != "plain-english"
            && raw_keys(sc, mac).is_empty()
            && default_keys(&sc.id, mac).is_empty()
        {
            continue;
        }
        if words.is_empty() {
            found.push(sc);
            continue;
        }
        let hay = format!(
            "{} {} {} {} {}",
            sc.label,
            sc.group,
            raw_keys(sc, mac),
            sc.note,
            sc.id
        )
        .to_lowercase();
        if words.iter().all(|w| hay.contains(w)) {
            found.push(sc);
        }
    }
    found
}

pub fn layout_columns(group_sizes: &[usize], n: usize) -> Vec<Vec<usize>> {
    let n = n.max(1);
    let mut cols: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut totals: Vec<usize> = vec![0; n];
    for (i, &size) in group_sizes.iter().enumerate() {
        let mut best = 0usize;
        for c in 1..n {
            if totals[c] < totals[best] {
                best = c;
            }
        }
        cols[best].push(i);
        totals[best] += size;
    }
    cols
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
    pub key: String,
}

pub fn parse_combo(text: &str) -> Option<Combo> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.split_whitespace().count() > 1 {
        return None;
    }
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut cmd = false;
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("ctrl+") {
            ctrl = true;
            rest = &rest[5..];
        } else if lower.starts_with("shift+") {
            shift = true;
            rest = &rest[6..];
        } else if lower.starts_with("alt+") {
            alt = true;
            rest = &rest[4..];
        } else if lower.starts_with("cmd+") {
            cmd = true;
            rest = &rest[4..];
        } else if lower.starts_with("super+") {
            cmd = true;
            rest = &rest[6..];
        } else if lower.starts_with("meta+") {
            cmd = true;
            rest = &rest[5..];
        } else {
            break;
        }
    }
    if rest.is_empty() {
        return None;
    }
    Some(Combo {
        ctrl,
        shift,
        alt,
        cmd,
        key: rest.to_ascii_lowercase(),
    })
}

pub fn combos_for(id: &str, mac: bool) -> Vec<Combo> {
    let keys = keys_for(id, mac);
    if keys.is_empty() {
        return Vec::new();
    }
    keys.split(" or ").filter_map(parse_combo).collect()
}

fn key_matches(combo_key: &str, shift: bool, key: &str) -> bool {
    if combo_key == key {
        return true;
    }
    match combo_key {
        "]" => key == "bracketright" || (shift && key == "braceright") || (shift && key == "}"),
        "[" => key == "bracketleft" || (shift && key == "braceleft") || (shift && key == "{"),
        _ => false,
    }
}

pub fn action_for(
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
    key: &str,
    mac: bool,
    supported: &dyn Fn(&str) -> bool,
) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    for sc in all() {
        if !supported(&sc.id) {
            continue;
        }
        for combo in combos_for(&sc.id, mac) {
            if combo.key == "click" {
                continue;
            }
            if combo.ctrl != ctrl
                || combo.shift != shift
                || combo.alt != alt
                || combo.cmd != cmd
            {
                continue;
            }
            if combo.key == "1..9" {
                if key.len() == 1 {
                    let b = key.as_bytes()[0];
                    if b.is_ascii_digit() && b != b'0' {
                        return Some(&sc.id);
                    }
                }
            } else if key_matches(&combo.key, combo.shift, &key) {
                return Some(&sc.id);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_mac() {
        assert_eq!(pretty("Cmd+T or Ctrl+Shift+T", true), "\u{2318}T or \u{2303}\u{21e7}T");
    }

    #[test]
    fn pretty_linux() {
        assert_eq!(pretty("Ctrl+Shift+T", false), "Ctrl+Shift+T");
    }

    #[test]
    fn caps_plus() {
        assert_eq!(caps("Ctrl++", false), vec![vec!["Ctrl".to_string(), "+".to_string()]]);
    }

    #[test]
    fn caps_three_alts() {
        let c = caps("Tab or Right or End", false);
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn first_key_mac() {
        assert_eq!(first_key("new-tab", true), "Cmd+T");
    }

    #[test]
    fn parse_slash() {
        let c = parse_combo("Ctrl+Shift+/").unwrap();
        assert!(c.ctrl && c.shift && !c.alt && !c.cmd);
        assert_eq!(c.key, "/");
    }

    #[test]
    fn parse_plus() {
        let c = parse_combo("Ctrl++").unwrap();
        assert!(c.ctrl && !c.shift);
        assert_eq!(c.key, "+");
    }

    #[test]
    fn action_new_tab() {
        assert_eq!(
            action_for(true, true, false, false, "t", false, &|_| true),
            Some("new-tab")
        );
    }

    #[test]
    fn action_next_tab() {
        assert_eq!(
            action_for(true, false, false, false, "pagedown", false, &|_| true),
            Some("next-tab")
        );
    }

    #[test]
    fn action_goto_tab() {
        assert_eq!(
            action_for(false, false, true, false, "3", false, &|_| true),
            Some("goto-tab")
        );
    }

    #[test]
    fn action_unsupported() {
        assert_eq!(
            action_for(true, true, false, false, "y", false, &|id| id != "next-sky"),
            None
        );
    }

    #[test]
    fn parse_bracket() {
        let c = parse_combo("Cmd+]").unwrap();
        assert!(c.cmd && !c.shift);
        assert_eq!(c.key, "]");
    }

    #[test]
    fn parse_shift_bracket() {
        let c = parse_combo("Cmd+Shift+]").unwrap();
        assert!(c.cmd && c.shift);
        assert_eq!(c.key, "]");
    }

    #[test]
    fn parse_cmd_alt_right() {
        let c = parse_combo("Cmd+Alt+Right").unwrap();
        assert!(c.cmd && c.alt);
        assert_eq!(c.key, "right");
    }

    #[test]
    fn parse_ctrl_cmd_f() {
        let c = parse_combo("Ctrl+Cmd+F").unwrap();
        assert!(c.ctrl && c.cmd);
        assert_eq!(c.key, "f");
    }

    #[test]
    fn mac_split_right_cmd_d() {
        assert_eq!(
            action_for(false, false, false, true, "d", true, &|_| true),
            Some("split-right")
        );
    }

    #[test]
    fn mac_split_down_cmd_shift_d() {
        assert_eq!(
            action_for(false, true, false, true, "d", true, &|_| true),
            Some("split-down")
        );
    }

    #[test]
    fn mac_next_pane_cmd_bracketright() {
        assert_eq!(
            action_for(false, false, false, true, "bracketright", true, &|_| true),
            Some("next-pane")
        );
    }

    #[test]
    fn mac_alt_right_no_action() {
        let text_ids = [
            "ghost-word",
            "word-move",
            "line-move",
            "word-delete",
            "line-delete",
        ];
        let supported = |id: &str| !text_ids.contains(&id);
        assert_eq!(
            action_for(false, false, true, false, "right", true, &supported),
            None
        );
        let any = action_for(false, false, true, false, "right", true, &|_| true);
        assert_ne!(any, Some("next-pane"));
        assert_ne!(any, Some("prev-pane"));
    }

    #[test]
    fn mac_text_rows_exist() {
        let rows = [
            ("word-move", "Alt+Left or Alt+Right"),
            ("line-move", "Cmd+Left or Cmd+Right"),
            ("word-delete", "Alt+Backspace"),
            ("line-delete", "Cmd+Backspace"),
        ];
        for (id, mac_keys) in rows {
            let sc = get(id).unwrap_or_else(|| panic!("missing row: {}", id));
            assert!(sc.keys.is_empty(), "linux keys for {}", id);
            assert_eq!(sc.mac_keys.as_str(), mac_keys, "mac keys for {}", id);
        }
    }

    #[test]
    fn mac_text_rows_parse() {
        let rows = [
            "Alt+Left or Alt+Right",
            "Cmd+Left or Cmd+Right",
            "Alt+Backspace",
            "Cmd+Backspace",
        ];
        for keys in rows {
            for part in keys.split(" or ") {
                assert!(parse_combo(part).is_some(), "does not parse: {}", part);
            }
        }
    }

    #[test]
    fn mac_backspace_pretty() {
        assert_eq!(pretty("Alt+Backspace", true), "\u{2325}\u{232b}");
        assert_eq!(pretty("Cmd+Backspace", true), "\u{2318}\u{232b}");
    }

    #[test]
    fn linux_backspace_pretty() {
        assert_eq!(pretty("Alt+Backspace", false), "Alt+Backspace");
    }

    #[test]
    fn mac_backspace_caps() {
        assert_eq!(
            caps("Alt+Backspace", true),
            vec![vec!["\u{2325}".to_string(), "\u{232b}".to_string()]]
        );
        assert_eq!(
            caps("Cmd+Backspace", true),
            vec![vec!["\u{2318}".to_string(), "\u{232b}".to_string()]]
        );
    }

    #[test]
    fn linux_alt_right_next_pane() {
        assert_eq!(
            action_for(false, false, true, false, "right", false, &|_| true),
            Some("next-pane")
        );
    }

    #[test]
    fn table_size_and_groups() {
        assert!(all().len() >= 36);
        let gs: Vec<String> = all().iter().map(|sc| sc.group.clone()).collect();
        for sc in all() {
            assert!(gs.iter().any(|g| g == &sc.group), "bad group: {}", sc.group);
        }
    }

    #[test]
    fn search_split() {
        let ids: Vec<String> = search("split", false, &|_| true)
            .into_iter()
            .map(|s| s.id.clone())
            .collect();
        assert_eq!(ids, vec!["split-right".to_string(), "split-down".to_string()]);
    }

    #[test]
    fn new_rows_exist() {
        for id in ["settings", "complete", "grab", "postcard"] {
            assert!(get(id).is_some(), "missing row: {}", id);
        }
        assert_eq!(first_key("settings", false), "Ctrl+,");
        assert_eq!(first_key("settings", true), "Cmd+,");
        assert_eq!(first_key("new-window", false), "Ctrl+Shift+N");
    }

    #[test]
    fn mac_delete_pretty() {
        assert_eq!(pretty("Delete", true), "\u{2326}");
        assert_eq!(pretty("Delete", false), "Delete");
    }

    // Super and Meta modifiers dropped on macOS in pretty and caps
    #[test]
    fn mac_super_meta_keep_cmd_glyph() {
        assert_eq!(pretty("Super+T", true), "\u{2318}T");
        assert_eq!(pretty("Meta+T", true), "\u{2318}T");
        assert_eq!(pretty("Cmd+Super+T", true), "\u{2318}T");
        assert_eq!(
            caps("Meta+T", true),
            vec![vec!["\u{2318}".to_string(), "T".to_string()]]
        );
        assert_eq!(
            caps("Super+Shift+T", true),
            vec![vec!["\u{21e7}".to_string(), "\u{2318}".to_string(), "T".to_string()]]
        );
    }

    #[test]
    fn user_keys_override() {
        let mut m = HashMap::new();
        m.insert("new-tab".to_string(), "Ctrl+Alt+N".to_string());
        set_user(m);
        assert_eq!(keys_for("new-tab", false), "Ctrl+Alt+N");
        assert_eq!(first_key("new-tab", false), "Ctrl+Alt+N");
        assert_eq!(
            action_for(true, false, true, false, "n", false, &|_| true),
            Some("new-tab")
        );
        assert_eq!(
            action_for(true, true, false, false, "t", false, &|_| true),
            None
        );
        set_user(HashMap::new());
        assert_eq!(keys_for("new-tab", false), "Ctrl+Shift+T");
        assert_eq!(first_key("new-tab", false), "Ctrl+Shift+T");
    }

    #[test]
    fn search_keeps_switched_off() {
        let mut m = HashMap::new();
        m.insert("new-tab".to_string(), String::new());
        set_user(m);
        let ids: Vec<String> = search("new tab", false, &|_| true)
            .into_iter()
            .map(|s| s.id.clone())
            .collect();
        assert!(ids.contains(&"new-tab".to_string()));
        set_user(HashMap::new());
    }

    #[test]
    fn pretty_prefix() {
        assert_eq!(pretty("Ctrl+B C", false), "Ctrl+B C");
        assert_eq!(pretty("Ctrl+B Shift+D", true), "\u{2303}B \u{21e7}D");
    }

    #[test]
    fn caps_prefix() {
        assert_eq!(
            caps("Ctrl+B C", false),
            vec![vec!["Ctrl".to_string(), "B".to_string(), "C".to_string()]]
        );
        assert_eq!(
            caps("Ctrl+B C", true),
            vec![vec!["\u{2303}".to_string(), "B".to_string(), "C".to_string()]]
        );
    }

    #[test]
    fn parse_combo_space_none() {
        assert_eq!(parse_combo("Ctrl+B C"), None);
    }

    #[test]
    fn action_shift_brace() {
        assert_eq!(
            action_for(false, true, false, true, "}", true, &|_| true),
            Some("next-tab")
        );
        assert_eq!(
            action_for(false, true, false, true, "{", true, &|_| true),
            Some("prev-tab")
        );
    }
}
