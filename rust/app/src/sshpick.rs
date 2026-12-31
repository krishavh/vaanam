// SSH host discovery (port of vaanam/hosts.py) and the SSH picker card.
// Recent hosts: Python stores ~/.config/vaanam/recent_hosts.json as a JSON array of
// strings (newest first, max 20). We use the same file name and format under the
// given data_dir so both apps share the data folder.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, AccessibleRole, Align, Box as GtkBox, Button, Entry, Label, Orientation, PolicyType, ScrolledWindow};

use crate::a11y;

const MAX_INCLUDE_DEPTH: usize = 5;
const MAX_RECENT: usize = 20;
const DEFAULT_PORT: &str = "22";

#[derive(Debug, Clone, PartialEq)]
pub struct Host {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: String,
}

fn home_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h),
        None => PathBuf::from("/"),
    }
}

fn expand_tilde(s: &str) -> PathBuf {
    if s == "~" {
        return home_dir();
    }
    if let Some(rest) = s.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(s)
}

fn ssh_dir() -> PathBuf {
    home_dir().join(".ssh")
}

fn is_glob_name(s: &str) -> bool {
    // Only '*' and '?' are glob characters; '[' is literal, as in glob_match.
    s.contains('*') || s.contains('?')
}

pub(crate) fn glob_match(pat: &str, name: &str) -> bool {
    // Only '*' and '?' in the file name part; '[' is treated literally.
    let p: Vec<char> = pat.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let mut pi = 0usize;
    let mut ni = 0usize;
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn expand_glob(pattern: &Path) -> Vec<PathBuf> {
    let s = pattern.to_string_lossy().to_string();
    let (dir_part, file_part) = match s.rfind('/') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => ("", s.as_str()),
    };
    if !is_glob_name(file_part) {
        return vec![pattern.to_path_buf()];
    }
    let dir = if dir_part.is_empty() {
        PathBuf::from(".")
    } else {
        PathBuf::from(dir_part)
    };
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if glob_match(file_part, &name) {
                out.push(ent.path());
            }
        }
    }
    out.sort();
    out
}

pub(crate) fn parse_line(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    // key [=] value
    let mut key_end = 0usize;
    for (i, c) in t.char_indices() {
        if c.is_whitespace() || c == '=' {
            key_end = i;
            break;
        }
        key_end = i + c.len_utf8();
    }
    if key_end == 0 {
        return None;
    }
    let key = t[..key_end].to_lowercase();
    let mut rest = &t[key_end..];
    rest = rest.trim_start();
    if let Some(r) = rest.strip_prefix('=') {
        rest = r.trim_start();
    }
    Some((key, rest.trim().to_string()))
}

fn parse_file(
    path: &Path,
    depth: usize,
    seen: &mut Vec<PathBuf>,
    out: &mut Vec<Host>,
    explicit: bool,
) {
    let rp = match fs::canonicalize(path) {
        Ok(p) => p,
        Err(_) => path.to_path_buf(),
    };
    if seen.iter().any(|p| p == &rp) {
        return;
    }
    seen.push(rp);
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return,
    };

    let mut current: Vec<usize> = Vec::new();
    let mut in_match = false;
    let mut assigned: Vec<(usize, &'static str)> = Vec::new();

    for raw in text.lines() {
        let (key, args) = match parse_line(raw) {
            Some(kv) => kv,
            None => continue,
        };
        match key.as_str() {
            "host" => {
                in_match = false;
                current.clear();
                for alias in args.split_whitespace() {
                    if alias.is_empty() || alias.starts_with('!') || alias.contains('*') || alias.contains('?') {
                        continue;
                    }
                    if out.iter().any(|h| h.alias == alias) {
                        continue;
                    }
                    let idx = out.len();
                    out.push(Host {
                        alias: alias.to_string(),
                        hostname: alias.to_string(),
                        user: String::new(),
                        port: DEFAULT_PORT.to_string(),
                    });
                    current.push(idx);
                }
            }
            "match" => {
                in_match = true;
                current.clear();
            }
            "include" => {
                if depth >= MAX_INCLUDE_DEPTH {
                    continue;
                }
                let base = if explicit {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
                } else {
                    ssh_dir()
                };
                for pat in args.split_whitespace() {
                    let p = expand_tilde(pat);
                    let full = if p.is_absolute() { p } else { base.join(p) };
                    for fp in expand_glob(&full) {
                        parse_file(&fp, depth + 1, seen, out, explicit);
                    }
                }
            }
            _ => {
                if in_match || current.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "hostname" => {
                        if !args.is_empty() {
                            for &idx in &current {
                                if !assigned.iter().any(|(i, k)| *i == idx && *k == "hostname") {
                                    out[idx].hostname = args.clone();
                                    assigned.push((idx, "hostname"));
                                }
                            }
                        }
                    }
                    "user" => {
                        if !args.is_empty() {
                            for &idx in &current {
                                if !assigned.iter().any(|(i, k)| *i == idx && *k == "user") {
                                    out[idx].user = args.clone();
                                    assigned.push((idx, "user"));
                                }
                            }
                        }
                    }
                    "port" => {
                        if let Ok(port) = args.parse::<u16>() {
                            if port > 0 {
                                for &idx in &current {
                                    if !assigned.iter().any(|(i, k)| *i == idx && *k == "port") {
                                        out[idx].port = port.to_string();
                                        assigned.push((idx, "port"));
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

pub fn load_hosts(path: Option<&Path>) -> Vec<Host> {
    let explicit = path.is_some();
    let p = match path {
        Some(p) => p.to_path_buf(),
        None => ssh_dir().join("config"),
    };
    let mut out = Vec::new();
    let mut seen = Vec::new();
    parse_file(&p, 0, &mut seen, &mut out, explicit);
    out
}

#[cfg(test)]
pub fn parse_config_text(text: &str) -> Vec<Host> {
    let mut out = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut in_match = false;
    let mut assigned: Vec<(usize, &'static str)> = Vec::new();

    for raw in text.lines() {
        let (key, args) = match parse_line(raw) {
            Some(kv) => kv,
            None => continue,
        };
        match key.as_str() {
            "host" => {
                in_match = false;
                current.clear();
                for alias in args.split_whitespace() {
                    if alias.is_empty() || alias.starts_with('!') || alias.contains('*') || alias.contains('?') {
                        continue;
                    }
                    if out.iter().any(|h: &Host| h.alias == alias) {
                        continue;
                    }
                    let idx = out.len();
                    out.push(Host {
                        alias: alias.to_string(),
                        hostname: alias.to_string(),
                        user: String::new(),
                        port: DEFAULT_PORT.to_string(),
                    });
                    current.push(idx);
                }
            }
            "match" => {
                in_match = true;
                current.clear();
            }
            "include" => {}
            _ => {
                if in_match || current.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "hostname" => {
                        if !args.is_empty() {
                            for &idx in &current {
                                if !assigned.iter().any(|(i, k)| *i == idx && *k == "hostname") {
                                    out[idx].hostname = args.clone();
                                    assigned.push((idx, "hostname"));
                                }
                            }
                        }
                    }
                    "user" => {
                        if !args.is_empty() {
                            for &idx in &current {
                                if !assigned.iter().any(|(i, k)| *i == idx && *k == "user") {
                                    out[idx].user = args.clone();
                                    assigned.push((idx, "user"));
                                }
                            }
                        }
                    }
                    "port" => {
                        if let Ok(port) = args.parse::<u16>() {
                            if port > 0 {
                                for &idx in &current {
                                    if !assigned.iter().any(|(i, k)| *i == idx && *k == "port") {
                                        out[idx].port = port.to_string();
                                        assigned.push((idx, "port"));
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

pub fn sorted_hosts(hosts: Vec<Host>, recent: &[String]) -> Vec<Host> {
    let mut idx: Vec<(String, usize)> = Vec::new();
    for (i, a) in recent.iter().enumerate() {
        if !idx.iter().any(|(x, _)| x == a) {
            idx.push((a.clone(), i));
        }
    }
    let mut first: Vec<(usize, Host)> = Vec::new();
    let mut rest: Vec<Host> = Vec::new();
    for h in hosts {
        if let Some((_, i)) = idx.iter().find(|(a, _)| a == &h.alias) {
            first.push((*i, h));
        } else {
            rest.push(h);
        }
    }
    first.sort_by_key(|(i, _)| *i);
    let mut out: Vec<Host> = first.into_iter().map(|(_, h)| h).collect();
    rest.sort_by(|a, b| a.alias.cmp(&b.alias));
    out.extend(rest);
    out
}

fn recent_path(data_dir: &Path) -> PathBuf {
    data_dir.join("recent_hosts.json")
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn parse_json_strings(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let n = chars.len();
    let mut out = Vec::new();
    while i < n && chars[i] != '[' {
        i += 1;
    }
    if i >= n {
        return out;
    }
    i += 1;
    let mut depth = 0usize;
    loop {
        while i < n && (chars[i].is_whitespace() || chars[i] == ',') {
            i += 1;
        }
        if i >= n {
            break;
        }
        if chars[i] == ']' {
            if depth == 0 {
                break;
            }
            depth -= 1;
            i += 1;
            continue;
        }
        if chars[i] == '[' || chars[i] == '{' {
            depth += 1;
            i += 1;
            continue;
        }
        if chars[i] == '}' {
            if depth > 0 {
                depth -= 1;
            }
            i += 1;
            continue;
        }
        if chars[i] != '"' {
            i += 1;
            continue;
        }
        i += 1;
        let mut s = String::new();
        while i < n {
            let c = chars[i];
            if c == '"' {
                i += 1;
                break;
            }
            if c == '\\' && i + 1 < n {
                i += 1;
                let e = chars[i];
                match e {
                    '"' => s.push('"'),
                    '\\' => s.push('\\'),
                    '/' => s.push('/'),
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'b' => s.push('\u{0008}'),
                    'f' => s.push('\u{000c}'),
                    'u' => {
                        let mut v = 0u32;
                        let mut k = 0;
                        while k < 4 && i + 1 < n {
                            i += 1;
                            if let Some(d) = chars[i].to_digit(16) {
                                v = v * 16 + d;
                            }
                            k += 1;
                        }
                        if (0xD800..=0xDBFF).contains(&v) {
                            // High surrogate: try to read a following \uXXXX low surrogate.
                            let mut j = i + 1;
                            let mut v2: Option<u32> = None;
                            if j + 1 < n && chars[j] == '\\' && chars[j + 1] == 'u' {
                                j += 2;
                                let mut val = 0u32;
                                let mut k2 = 0;
                                while k2 < 4 && j < n {
                                    if let Some(d) = chars[j].to_digit(16) {
                                        val = val * 16 + d;
                                    }
                                    j += 1;
                                    k2 += 1;
                                }
                                if k2 == 4 {
                                    v2 = Some(val);
                                }
                            }
                            if let Some(low) = v2 {
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let cp = 0x10000 + ((v - 0xD800) << 10) + (low - 0xDC00);
                                    if let Some(ch) = char::from_u32(cp) {
                                        s.push(ch);
                                    } else {
                                        s.push('\u{FFFD}');
                                    }
                                    i = j - 1;
                                } else {
                                    s.push('\u{FFFD}');
                                }
                            } else {
                                s.push('\u{FFFD}');
                            }
                        } else if (0xDC00..=0xDFFF).contains(&v) {
                            s.push('\u{FFFD}');
                        } else if let Some(ch) = char::from_u32(v) {
                            s.push(ch);
                        } else {
                            s.push('\u{FFFD}');
                        }
                    }
                    other => s.push(other),
                }
                i += 1;
            } else {
                s.push(c);
                i += 1;
            }
        }
        if depth == 0 {
            out.push(s);
        }
    }
    out
}

pub fn recent_aliases(data_dir: &Path) -> Vec<String> {
    let p = recent_path(data_dir);
    let text = match fs::read_to_string(&p) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let mut v = parse_json_strings(&text);
    v.truncate(MAX_RECENT);
    v
}

pub fn remember(data_dir: &Path, alias: &str) {
    if alias.is_empty() {
        return;
    }
    let mut items = recent_aliases(data_dir);
    items.retain(|a| a != alias);
    items.insert(0, alias.to_string());
    items.truncate(MAX_RECENT);
    let mut json = String::from("[");
    for (i, a) in items.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        json.push('"');
        json.push_str(&json_escape(a));
        json.push('"');
    }
    json.push(']');
    let p = recent_path(data_dir);
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = p.with_extension(format!("tmp.{}", std::process::id()));
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(&tmp, &p);
    }
}

fn host_detail(h: &Host) -> String {
    let mut detail = String::new();
    if !h.user.is_empty() {
        detail.push_str(&h.user);
        detail.push('@');
    }
    if !h.hostname.is_empty() {
        detail.push_str(&h.hostname);
    }
    if !h.port.is_empty() && h.port != DEFAULT_PORT {
        detail.push(':');
        detail.push_str(&h.port);
    }
    detail
}

fn valid_alias(alias: &str) -> bool {
    if alias.is_empty() || alias.len() > 120 || alias.starts_with('-') {
        return false;
    }
    alias.chars().all(|c| {
        if c.is_whitespace() || c.is_control() {
            return false;
        }
        !matches!(
            c,
            ';' | '&' | '|' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '"' | '\''
                | '*' | '?' | '[' | ']' | '{' | '}' | '!' | '~' | '#' | '=' | '%' | '^'
                | '/'
        )
    })
}

pub fn ssh_command(base: &str, alias: &str) -> Option<String> {
    if !valid_alias(alias) {
        return None;
    }
    // A line break in the setting would run half a command.
    let b: String = base.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let b = if b.is_empty() { "ssh" } else { b.as_str() };
    Some(format!("{} {}", b, alias))
}

pub fn matches(host: &Host, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    host.alias.to_lowercase().contains(&q)
        || host.hostname.to_lowercase().contains(&q)
        || host.user.to_lowercase().contains(&q)
}

// ---------------------------------------------------------------------------
// Picker card
// ---------------------------------------------------------------------------

type PickCb = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

pub struct SshPick {
    root: GtkBox,
    entry: Entry,
    list: GtkBox,
    scroll: ScrolledWindow,
    open: Rc<RefCell<bool>>,
    accent: RefCell<String>,
    css: gtk4::CssProvider,
    hosts: RefCell<Vec<Host>>,
    visible: RefCell<Vec<Host>>,
    selected: RefCell<Option<usize>>,
    row_widgets: RefCell<Vec<gtk4::Widget>>,
    pick_cb: PickCb,
    closed_cb: ClosedCb,
    self_weak: Weak<SshPick>,
    last_said: RefCell<String>,
}

fn css_text(accent: &str) -> String {
    format!(
        ".vssh-card {{ background-image: none; background-color: rgba(11,14,24,0.985); border-radius: 16px; border: 1px solid rgba(255,255,255,0.14); padding: 14px 16px; box-shadow: 0 18px 60px rgba(0,0,0,0.60), 0 0 0 4000px rgba(3,5,10,0.52); }}\n\
         .vssh-title {{ color: {}; font-size: 8.5pt; letter-spacing: 2px; }}\n\
         .vssh-entry {{ background-color: transparent; border: none; border-bottom: 1px solid alpha(currentColor, 0.18); box-shadow: none; outline: none; }}\n\
         .vssh-entry:focus {{ background-color: transparent; border: none; border-bottom: 1px solid alpha(currentColor, 0.18); box-shadow: none; }}\n\
         .vssh-entry selection {{ background-color: alpha({}, 0.35); color: inherit; }}\n\
         .vssh-row {{ background-color: transparent; border-radius: 8px; padding: 6px 8px; }}\n\
         .vssh-row-sel {{ background-color: alpha(currentColor, 0.10); }}\n\
         .vssh-sub {{ opacity: 0.60; }}\n\
         .vssh-hint {{ opacity: 0.60; font-size: 9pt; }}\n\
         .vssh-empty {{ opacity: 0.60; }}\n",
        accent, accent
    )
}

impl SshPick {
    pub fn new() -> Rc<SshPick> {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("vssh-card");
        root.set_size_request(520, -1);
        root.set_halign(Align::Center);
        root.set_valign(Align::Start);
        root.set_margin_top(72);
        root.set_visible(false);
        a11y::part(&root, AccessibleRole::Dialog, "Connect with SSH");

        let title = Label::new(Some("SSH"));
        title.add_css_class("vssh-title");
        title.set_xalign(0.0);
        root.append(&title);

        let entry = Entry::new();
        entry.set_placeholder_text(Some("Type a host, then Enter"));
        entry.set_hexpand(true);
        entry.set_has_frame(false);
        entry.add_css_class("vssh-entry");
        a11y::name(&entry, "Search hosts");
        root.append(&entry);

        let scroll = ScrolledWindow::new();
        scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        scroll.set_max_content_height(440);
        scroll.set_propagate_natural_height(true);
        scroll.set_vexpand(false);

        let list = GtkBox::new(Orientation::Vertical, 2);
        list.add_css_class("vssh-list");
        a11y::role(&list, AccessibleRole::List);
        a11y::name(&list, "Hosts");
        scroll.set_child(Some(&list));
        root.append(&scroll);

        let hint = Label::new(Some(
            "\u{2191} \u{2193} choose  \u{00b7}  \u{23ce} open in a new tab  \u{00b7}  esc close",
        ));
        hint.add_css_class("vssh-hint");
        hint.set_xalign(0.0);
        hint.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&hint);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css, &css_text("#7fe0c0"));
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let ov = Rc::new_cyclic(|weak| {
            let weak = weak.clone();
            let pick = SshPick {
                root,
                entry: entry.clone(),
                list,
                scroll,
                open: Rc::new(RefCell::new(false)),
                accent: RefCell::new("#7fe0c0".to_string()),
                css,
                hosts: RefCell::new(Vec::new()),
                visible: RefCell::new(Vec::new()),
                selected: RefCell::new(None),
                row_widgets: RefCell::new(Vec::new()),
                pick_cb: Rc::new(RefCell::new(None)),
                closed_cb: Rc::new(RefCell::new(None)),
                self_weak: weak.clone(),
                last_said: RefCell::new(String::new()),
            };

            {
                let w = weak.clone();
                entry.connect_changed(move |e| {
 crate::crash::guard("changed", || {
                    if let Some(p) = w.upgrade() {
                        let text = e.text().to_string();
                        p.rebuild(&text);
                    }
                });
});
            }

            {
                let w = weak.clone();
                let key_ctl = gtk4::EventControllerKey::new();
                key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
                key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                    let p = match w.upgrade() {
                        Some(p) => p,
                        None => return glib::Propagation::Proceed,
                    };
                    if keyval == gtk4::gdk::Key::Escape {
                        p.close();
                        return glib::Propagation::Stop;
                    }
                    if keyval == gtk4::gdk::Key::Down
                        || (mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                            && keyval == gtk4::gdk::Key::n)
                    {
                        p.move_selection(1);
                        return glib::Propagation::Stop;
                    }
                    if keyval == gtk4::gdk::Key::Up
                        || (mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                            && keyval == gtk4::gdk::Key::p)
                    {
                        p.move_selection(-1);
                        return glib::Propagation::Stop;
                    }
                    if keyval == gtk4::gdk::Key::Return
                        || keyval == gtk4::gdk::Key::KP_Enter
                        || keyval == gtk4::gdk::Key::ISO_Enter
                    {
                        p.activate_selected();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                }).unwrap_or(glib::Propagation::Proceed));
                entry.add_controller(key_ctl);
            }

            {
                let w = weak.clone();
                entry.connect_activate(move |_e| {
 crate::crash::guard("activate", || {
                    if let Some(p) = w.upgrade() {
                        if !p.is_open() {
                            return;
                        }
                        p.activate_selected();
                    }
                });
});
            }

            pick
        });

        ov
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        crate::omarchy::style(&self.css, &css_text(hex));
    }

    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    pub fn open(&self, hosts: Vec<Host>) {
        *self.hosts.borrow_mut() = hosts;
        *self.open.borrow_mut() = true;
        self.root.set_visible(true);
        self.last_said.borrow_mut().clear();
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        }
        self.rebuild("");
        self.entry.grab_focus();
    }

    pub fn close(&self) {
        if !*self.open.borrow() {
            return;
        }
        *self.open.borrow_mut() = false;
        self.root.set_visible(false);
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn set_filter(&self, text: &str) {
        if self.entry.text().as_str() != text {
            self.entry.set_text(text);
        } else {
            self.rebuild(text);
        }
    }

    pub fn move_selection(&self, delta: i32) {
        let n = self.visible.borrow().len();
        if n == 0 {
            *self.selected.borrow_mut() = None;
            return;
        }
        let cur = *self.selected.borrow();
        let next = match cur {
            None => {
                if delta >= 0 {
                    0usize
                } else {
                    n - 1
                }
            }
            Some(i) => {
                let j = i as i32 + delta;
                if j < 0 {
                    0
                } else if j >= n as i32 {
                    n - 1
                } else {
                    j as usize
                }
            }
        };
        *self.selected.borrow_mut() = Some(next);
        self.apply_selection();
        self.announce_selection();
    }

    pub fn selected_alias(&self) -> Option<String> {
        let sel = *self.selected.borrow();
        let vis = self.visible.borrow();
        sel.and_then(|i| vis.get(i).map(|h| h.alias.clone()))
    }

    pub fn activate_selected(&self) -> bool {
        let alias = if let Some(a) = self.selected_alias() {
            a
        } else {
            let text = self.entry.text().to_string();
            let t = text.trim();
            if t.is_empty() || !valid_alias(t) {
                return false;
            }
            t.to_string()
        };
        let cb = self.pick_cb.borrow().clone();
        self.close();
        if let Some(f) = cb {
            f(&alias);
        }
        true
    }

    pub fn connect_pick<F: Fn(&str) + 'static>(&self, f: F) {
        *self.pick_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn dump(&self) -> String {
        let open = *self.open.borrow();
        let rows = self.visible.borrow().len();
        let sel = self.selected_alias().unwrap_or_else(|| "-".to_string());
        let filter = self.entry.text().to_string().replace('"', "\\\"");
        format!(
            "SSH open={} rows={} sel={} filter=\"{}\"",
            open, rows, sel, filter
        )
    }

    fn rebuild(&self, query: &str) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        self.row_widgets.borrow_mut().clear();
        *self.selected.borrow_mut() = None;

        let hosts = self.hosts.borrow();
        let filtered: Vec<Host> = hosts
            .iter()
            .filter(|h| matches(h, query))
            .cloned()
            .collect();
        let empty_hosts = hosts.is_empty();
        drop(hosts);
        *self.visible.borrow_mut() = filtered;

        if empty_hosts {
            let lbl = Label::new(Some("No hosts in ~/.ssh/config"));
            lbl.add_css_class("vssh-empty");
            lbl.set_xalign(0.0);
            lbl.set_margin_top(8);
            lbl.set_margin_bottom(8);
            self.list.append(&lbl);
            return;
        }

        let vis = self.visible.borrow().clone();
        if vis.is_empty() {
            let lbl = Label::new(Some("No host matches."));
            lbl.add_css_class("vssh-empty");
            lbl.set_xalign(0.0);
            lbl.set_margin_top(8);
            lbl.set_margin_bottom(8);
            self.list.append(&lbl);
            return;
        }

        let total = vis.len();
        for (i, host) in vis.iter().enumerate() {
            let (row, widget) = self.make_row(host, i + 1, total);
            self.row_widgets.borrow_mut().push(widget);
            self.list.append(&row);
        }

        *self.selected.borrow_mut() = Some(0);
        self.apply_selection();
        self.announce_selection();
    }

    fn apply_selection(&self) {
        let selected = *self.selected.borrow();
        let widgets = self.row_widgets.borrow();
        for (i, w) in widgets.iter().enumerate() {
            if Some(i) == selected {
                w.add_css_class("vssh-row-sel");
                a11y::chosen(w, true);
            } else {
                w.remove_css_class("vssh-row-sel");
                a11y::chosen(w, false);
            }
        }
        if let Some(i) = selected {
            if let Some(w) = widgets.get(i) {
                self.scroll_to_row(w);
            }
        }
    }

    fn announce_selection(&self) {
        if !*self.open.borrow() {
            return;
        }
        let sel = *self.selected.borrow();
        let vis = self.visible.borrow();
        let total = vis.len();
        let host = match sel.and_then(|i| vis.get(i)) {
            Some(h) => h.clone(),
            None => {
                drop(vis);
                let mut last = self.last_said.borrow_mut();
                if last.as_str() != "Nothing found" {
                    *last = "Nothing found".to_string();
                    drop(last);
                    a11y::say(&self.entry, "Nothing found", false);
                }
                return;
            }
        };
        drop(vis);
        let detail = host_detail(&host);
        let pos = sel.unwrap_or(0) + 1;
        let words = a11y::row_words(&host.alias, &detail, pos, total);
        {
            let mut last = self.last_said.borrow_mut();
            if last.as_str() == words.as_str() {
                return;
            }
            *last = words.clone();
        }
        a11y::say(&self.entry, &words, false);
    }

    fn scroll_to_row(&self, row: &gtk4::Widget) {
        let adj = self.scroll.vadjustment();
        let bounds = match row.compute_bounds(&self.list) {
            Some(b) => b,
            None => return,
        };
        let top = bounds.y() as f64;
        let bottom = top + bounds.height() as f64;
        let page = adj.page_size();
        let value = adj.value();
        if top < value {
            adj.set_value(top);
        } else if bottom > value + page {
            adj.set_value(bottom - page);
        }
    }

    fn make_row(&self, host: &Host, pos: usize, total: usize) -> (Button, gtk4::Widget) {
        let btn = Button::new();
        btn.add_css_class("flat");
        btn.add_css_class("vssh-row");
        btn.set_hexpand(true);
        btn.set_valign(Align::Center);

        let content = GtkBox::new(Orientation::Horizontal, 10);
        content.set_hexpand(true);

        let alias_lbl = Label::new(Some(&host.alias));
        alias_lbl.add_css_class("vssh-alias");
        alias_lbl.set_xalign(0.0);
        content.append(&alias_lbl);

        let detail = host_detail(host);
        if !detail.is_empty() {
            let sub_lbl = Label::new(Some(&detail));
            sub_lbl.add_css_class("vssh-sub");
            sub_lbl.set_xalign(0.0);
            sub_lbl.set_ellipsize(pango::EllipsizeMode::End);
            content.append(&sub_lbl);
        }

        btn.set_child(Some(&content));

        a11y::role(&btn, AccessibleRole::ListItem);
        let words = a11y::row_words(&host.alias, &detail, pos, total);
        a11y::name(&btn, &words);
        a11y::place(&btn, pos, total);

        let alias = host.alias.clone();
        let weak = self.self_weak.clone();
        btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
            let pick = match weak.upgrade() {
                Some(p) => p,
                None => return,
            };
            *pick.open.borrow_mut() = false;
            pick.root.set_visible(false);
            if !pick.entry.text().is_empty() {
                pick.entry.set_text("");
            }
            let cb = pick.pick_cb.borrow().clone();
            if let Some(f) = cb {
                f(&alias);
            }
            let c = pick.closed_cb.borrow().clone();
            if let Some(g) = c {
                g();
            }
        });
});

        let widget: gtk4::Widget = btn.clone().upcast();
        (btn, widget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_and_wildcard() {
        let text = "\
# comment
Host pi4
    HostName 192.0.2.10
    User pi
    Port 2222

Host box
    HostName=box.local
    User=alice

Host *.example.com
    User nobody
";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "pi4");
        assert_eq!(hosts[0].hostname, "192.0.2.10");
        assert_eq!(hosts[0].user, "pi");
        assert_eq!(hosts[0].port, "2222");
        assert_eq!(hosts[1].alias, "box");
        assert_eq!(hosts[1].hostname, "box.local");
        assert_eq!(hosts[1].user, "alice");
        assert_eq!(hosts[1].port, "22");
    }

    #[test]
    fn parse_two_aliases_on_one_line() {
        let text = "Host a b\n    HostName shared\n";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "a");
        assert_eq!(hosts[1].alias, "b");
        assert_eq!(hosts[0].hostname, "shared");
        assert_eq!(hosts[1].hostname, "shared");
    }

    #[test]
    fn parse_case_insensitive_keys() {
        let text = "HOST pi\n    hostname 1.2.3.4\n    USER bob\n    port 2200\n";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname, "1.2.3.4");
        assert_eq!(hosts[0].user, "bob");
        assert_eq!(hosts[0].port, "2200");
    }

    #[test]
    fn parse_equals_separator() {
        let text = "Host pi\n    HostName=1.2.3.4\n    User=pi\n    Port=22\n";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname, "1.2.3.4");
        assert_eq!(hosts[0].user, "pi");
        assert_eq!(hosts[0].port, "22");
    }

    #[test]
    fn parse_comments_and_blank_lines() {
        let text = "\n# top\n\nHost pi\n# inside\n    HostName 1.2.3.4\n\n";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname, "1.2.3.4");
    }

    #[test]
    fn sorted_hosts_recent_first_then_alpha() {
        let hosts = vec![
            Host { alias: "zeta".into(), hostname: "zeta".into(), user: "".into(), port: "22".into() },
            Host { alias: "alpha".into(), hostname: "alpha".into(), user: "".into(), port: "22".into() },
            Host { alias: "pi4".into(), hostname: "pi4".into(), user: "".into(), port: "22".into() },
            Host { alias: "box".into(), hostname: "box".into(), user: "".into(), port: "22".into() },
        ];
        let recent = vec!["pi4".to_string(), "box".to_string()];
        let out = sorted_hosts(hosts, &recent);
        let names: Vec<&str> = out.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["pi4", "box", "alpha", "zeta"]);
    }

    #[test]
    fn ssh_command_validation() {
        assert_eq!(ssh_command("ssh", "bad host"), None);
        assert_eq!(ssh_command("ssh", "pi@box"), Some("ssh pi@box".to_string()));
        assert_eq!(ssh_command("", "pi4"), Some("ssh pi4".to_string()));
        assert_eq!(ssh_command("ssh -p 2222", "pi4"), Some("ssh -p 2222 pi4".to_string()));
        assert_eq!(ssh_command("ssh", ""), None);
        assert_eq!(ssh_command("ssh", "a".repeat(121).as_str()), None);
    }

    #[test]
    fn remember_and_recent_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("vaanam-ssh-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for i in 0..25 {
            remember(&dir, &format!("host{}", i));
        }
        remember(&dir, "host5");
        let rec = recent_aliases(&dir);
        assert_eq!(rec.len(), 20);
        assert_eq!(rec[0], "host5");
        assert_eq!(rec.iter().filter(|a| *a == "host5").count(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_case_insensitive() {
        let h = Host {
            alias: "Pi4".into(),
            hostname: "192.0.2.10".into(),
            user: "pi".into(),
            port: "22".into(),
        };
        assert!(matches(&h, "pi4"));
        assert!(matches(&h, "192.0"));
        assert!(matches(&h, "PI"));
        assert!(!matches(&h, "zzz"));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-ssh-test-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parse_line_edge_cases() {
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("   "), None);
        assert_eq!(parse_line("  # comment"), None);
        assert_eq!(parse_line("="), None);
        assert_eq!(parse_line("Host"), Some(("host".into(), "".into())));
        assert_eq!(parse_line("Host=தமிழ்"), Some(("host".into(), "தமிழ்".into())));
        assert_eq!(parse_line("Host\tpi4"), Some(("host".into(), "pi4".into())));
        assert_eq!(parse_line("Host = pi4"), Some(("host".into(), "pi4".into())));
    }

    #[test]
    fn parse_config_text_empty_and_comments() {
        assert!(parse_config_text("").is_empty());
        assert!(parse_config_text("\n# only\n\n").is_empty());
        assert!(parse_config_text("Host\n").is_empty());
        assert!(parse_config_text("Host !neg *.wild a?c\n").is_empty());
    }

    #[test]
    fn parse_config_text_first_assignment_wins_and_match_ignored() {
        let text = "\
Match host foo
    HostName ignored
Host a
    HostName first
    HostName second
    User u1
    User u2
    Port 2200
    Port 2201
";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname, "first");
        assert_eq!(hosts[0].user, "u1");
        assert_eq!(hosts[0].port, "2200");
    }

    #[test]
    fn parse_config_text_duplicate_alias_keeps_first() {
        let text = "Host a\n HostName one\nHost a\n HostName two\nHost b\n HostName three\n";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "a");
        assert_eq!(hosts[0].hostname, "one");
        assert_eq!(hosts[1].alias, "b");
        assert_eq!(hosts[1].hostname, "three");
    }

    #[test]
    fn parse_config_text_non_ascii_and_long_input() {
        let long_host = "x".repeat(5000);
        let text = format!("Host தமிழ்\n    HostName {}\n    User பயனர்\n", long_host);
        let hosts = parse_config_text(&text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "தமிழ்");
        assert_eq!(hosts[0].hostname, long_host);
        assert_eq!(hosts[0].user, "பயனர்");
    }

    #[test]
    fn parse_config_text_ends_with_multibyte_no_newline() {
        let text = "Host emoji😀\n    HostName தமிழ்";
        let hosts = parse_config_text(text);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "emoji😀");
        assert_eq!(hosts[0].hostname, "தமிழ்");
    }

    #[test]
    fn glob_match_edge_cases() {
        assert!(glob_match("", ""));
        assert!(!glob_match("", "a"));
        assert!(glob_match("*", ""));
        assert!(glob_match("*", "anything"));
        assert!(!glob_match("?", ""));
        assert!(glob_match("?", "த"));
        assert!(glob_match("a*b", "ab"));
        assert!(glob_match("a*b", "axxxb"));
        assert!(!glob_match("a*b", "a"));
        assert!(glob_match("a[bc]", "a[bc]"));
        assert!(!glob_match("a[bc]", "ab"));
        assert!(glob_match("தமிழ்*", "தமிழ்abc"));
    }

    #[test]
    fn expand_glob_temp_dir() {
        let dir = temp_dir("expand_glob");
        fs::write(dir.join("a.txt"), "").unwrap();
        fs::write(dir.join("b.txt"), "").unwrap();
        fs::write(dir.join("c.log"), "").unwrap();
        fs::write(dir.join("star*name"), "").unwrap();

        let mut got: Vec<String> = expand_glob(&dir.join("*.txt"))
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        got.sort();
        assert_eq!(got, vec!["a.txt", "b.txt"]);

        let mut got2: Vec<String> = expand_glob(&dir.join("?.txt"))
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        got2.sort();
        assert_eq!(got2, vec!["a.txt", "b.txt"]);

        assert!(expand_glob(&dir.join("nomatch*")).is_empty());
        assert_eq!(expand_glob(&dir.join("plain.txt")), vec![dir.join("plain.txt")]);
        assert!(expand_glob(&dir.join("missingdir").join("*.txt")).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_escape_non_ascii_and_controls() {
        assert_eq!(json_escape("தமிழ்😀e\u{0301}"), "தமிழ்😀e\u{0301}");
        assert_eq!(json_escape("\"\\\n\r\t"), "\\\"\\\\\\n\\r\\t");
        assert_eq!(json_escape("\u{0001}\u{001f}"), "\\u0001\\u001f");
        assert_eq!(json_escape(" "), " ");
    }

    #[test]
    fn parse_json_strings_basic_and_malformed() {
        assert!(parse_json_strings("").is_empty());
        assert!(parse_json_strings("no array here").is_empty());
        assert!(parse_json_strings("[]").is_empty());
        assert_eq!(parse_json_strings("[\"a\", \"b\"]"), vec!["a", "b"]);
        assert_eq!(
            parse_json_strings("[\"a\", 123, true, null, \"b\"]"),
            vec!["a", "b"]
        );
        assert_eq!(
            parse_json_strings("[\"a\\\"b\", \"c\\\\d\", \"e\\nf\"]"),
            vec!["a\"b", "c\\d", "e\nf"]
        );
        assert_eq!(parse_json_strings("[\"abc\\"), vec!["abc\\"]);
        assert_eq!(parse_json_strings("[\"\\u12").len(), 1);
    }

    #[test]
    fn parse_json_strings_ignores_non_string_elements() {
        let text = "[\"a\", 1, true, null, {\"k\":\"v\"}, [\"b\"], \"c\"]";
        assert_eq!(parse_json_strings(text), vec!["a", "c"]);
    }

    #[test]
    fn parse_json_strings_surrogate_pair_emoji() {
        let text = "[\"\\uD83D\\uDE00\"]";
        assert_eq!(parse_json_strings(text), vec!["😀"]);
    }

    #[test]
    fn parse_json_strings_surrogate_edges() {
        assert_eq!(parse_json_strings("[\"\\uD83Dx\"]"), vec!["\u{FFFD}x"]);
        assert_eq!(parse_json_strings("[\"\\uD83D\\u0041\"]"), vec!["\u{FFFD}A"]);
        assert_eq!(parse_json_strings("[\"\\uD83D\"]"), vec!["\u{FFFD}"]);
        assert_eq!(parse_json_strings("[\"\\uDC00\"]"), vec!["\u{FFFD}"]);
    }

    #[test]
    fn recent_aliases_missing_and_wrong_types() {
        let dir = temp_dir("recent_missing");
        assert!(recent_aliases(&dir).is_empty());

        let p = recent_path(&dir);
        fs::write(&p, "[\"a\", 1, true, null, \"b\"]").unwrap();
        assert_eq!(recent_aliases(&dir), vec!["a", "b"]);

        fs::write(&p, "not json").unwrap();
        assert!(recent_aliases(&dir).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remember_empty_and_non_ascii_and_quotes() {
        let dir = temp_dir("remember_edges");
        remember(&dir, "");
        assert!(recent_aliases(&dir).is_empty());

        remember(&dir, "தமிழ்");
        remember(&dir, "a\"b");
        remember(&dir, "தமிழ்");
        let rec = recent_aliases(&dir);
        assert_eq!(rec, vec!["தமிழ்".to_string(), "a\"b".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_alias_boundaries() {
        assert!(!valid_alias(""));
        assert!(valid_alias(&"a".repeat(120)));
        assert!(!valid_alias(&"a".repeat(121)));
        assert!(valid_alias("pi@box:22"));
        assert!(valid_alias("a.b_c-d"));
        assert!(!valid_alias("bad host"));
        assert!(valid_alias("தமிழ்"));
        assert!(!valid_alias("a/b"));
    }

    #[test]
    fn ssh_command_whitespace_and_unicode() {
        assert_eq!(ssh_command("   ", "pi4"), Some("ssh pi4".to_string()));
        assert_eq!(
            ssh_command("ssh\t-p\n2222", "pi4"),
            Some("ssh -p 2222 pi4".to_string())
        );
        assert_eq!(ssh_command("ssh", "தமிழ்"), Some("ssh தமிழ்".to_string()));
        assert_eq!(ssh_command("ssh", &"a".repeat(120)), Some(format!("ssh {}", "a".repeat(120))));
        assert_eq!(ssh_command("ssh", &"a".repeat(121)), None);
    }

    #[test]
    fn ssh_command_keeps_quotes() {
        let base = "ssh -o \"ProxyCommand=/opt/homebrew/bin/nc %h %p\"";
        assert_eq!(
            ssh_command(base, "pi4"),
            Some(format!("{} pi4", base))
        );
        assert_eq!(ssh_command("ssh", "café"), Some("ssh café".to_string()));
        assert_eq!(ssh_command("ssh", "தமிழ்"), Some("ssh தமிழ்".to_string()));
        assert_eq!(ssh_command("ssh", "bad host"), None);
    }

    #[test]
    fn valid_alias_unicode() {
        assert!(valid_alias("தமிழ்"));
        assert!(valid_alias("café"));
        assert!(valid_alias("e\u{0301}"));
        assert!(valid_alias("pi@box:22"));
        assert!(!valid_alias("a;b"));
        assert!(!valid_alias("a b"));
        assert!(!valid_alias("a$b"));
    }

    #[test]
    #[ignore = "needs a screen; run alone"]
    fn row_click_closes_picker() {
        gtk4::init().expect("screen");
        let pick = SshPick::new();
        let closed = Rc::new(RefCell::new(0u32));
        let closed2 = closed.clone();
        pick.connect_closed(move || {
            *closed2.borrow_mut() += 1;
        });
        let picked = Rc::new(RefCell::new(0u32));
        let picked2 = picked.clone();
        pick.connect_pick(move |_| {
            *picked2.borrow_mut() += 1;
        });
        let hosts = vec![Host {
            alias: "pi4".into(),
            hostname: "192.0.2.10".into(),
            user: "pi".into(),
            port: "22".into(),
        }];
        pick.open(hosts);
        assert!(pick.is_open());
        let btn = pick.row_widgets.borrow()[0]
            .clone()
            .downcast::<Button>()
            .expect("row button");
        btn.emit_clicked();
        assert!(!pick.is_open());
        assert_eq!(*closed.borrow(), 1);
        assert_eq!(*picked.borrow(), 1);
        pick.open(vec![Host {
            alias: "box".into(),
            hostname: "box".into(),
            user: "".into(),
            port: "22".into(),
        }]);
        assert!(pick.is_open());
        assert!(pick.activate_selected());
        assert!(!pick.is_open());
        assert_eq!(*closed.borrow(), 2);
    }

    #[test]
    fn matches_empty_unicode_and_combining() {
        let h = Host {
            alias: "தமிழ்".into(),
            hostname: "e\u{0301}xample".into(),
            user: "😀user".into(),
            port: "22".into(),
        };
        assert!(matches(&h, ""));
        assert!(matches(&h, "   "));
        assert!(matches(&h, "தமி"));
        assert!(matches(&h, "E\u{0301}"));
        assert!(matches(&h, "😀"));
        assert!(!matches(&h, "zzz"));
    }

    #[test]
    fn sorted_hosts_empty_and_missing_recent() {
        assert!(sorted_hosts(Vec::new(), &[]).is_empty());
        let hosts = vec![
            Host { alias: "b".into(), hostname: "b".into(), user: "".into(), port: "22".into() },
            Host { alias: "a".into(), hostname: "a".into(), user: "".into(), port: "22".into() },
        ];
        let out = sorted_hosts(hosts.clone(), &["missing".to_string(), "b".to_string(), "b".to_string()]);
        let names: Vec<&str> = out.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["b", "a"]);
    }

    #[test]
    fn load_hosts_missing_and_include() {
        let dir = temp_dir("load_hosts");
        assert!(load_hosts(Some(&dir.join("missing.conf"))).is_empty());

        fs::write(dir.join("inc.conf"), "Host included\n    HostName 192.0.2.5\n").unwrap();
        fs::write(
            dir.join("main.conf"),
            "Host main\n    HostName 192.0.2.1\nInclude inc.conf\n",
        )
        .unwrap();
        let hosts = load_hosts(Some(&dir.join("main.conf")));
        let names: Vec<&str> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["main", "included"]);
        assert_eq!(hosts[1].hostname, "192.0.2.5");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn expand_glob_literal_bracket_name() {
        let dir = temp_dir("expand_glob_bracket");
        let literal = dir.join("a[bc]");
        assert_eq!(expand_glob(&literal), vec![literal.clone()]);
        fs::write(&literal, "").unwrap();
        assert_eq!(expand_glob(&literal), vec![literal.clone()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ssh_command_control_chars_and_alias_charset() {
        assert_eq!(
            ssh_command("ssh", "pi@box:22"),
            Some("ssh pi@box:22".to_string())
        );
        assert_eq!(
            ssh_command("ssh\u{0001}-p", "pi4"),
            Some("ssh -p pi4".to_string())
        );
        assert_eq!(ssh_command("ssh", "a;b"), None);
    }

    #[test]
    fn load_hosts_include_inside_match_and_duplicate_alias() {
        let dir = temp_dir("load_hosts_match_include");
        fs::write(
            dir.join("inc.conf"),
            "Host included\n    HostName 192.0.2.5\nHost main\n    HostName 192.0.2.9\n",
        )
        .unwrap();
        fs::write(
            dir.join("main.conf"),
            "Host main\n    HostName 192.0.2.1\nMatch host foo\n    Include inc.conf\n",
        )
        .unwrap();
        let hosts = load_hosts(Some(&dir.join("main.conf")));
        let names: Vec<&str> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, vec!["main", "included"]);
        assert_eq!(hosts[0].hostname, "192.0.2.1");
        assert_eq!(hosts[1].hostname, "192.0.2.5");
        let _ = fs::remove_dir_all(&dir);
    }
}
