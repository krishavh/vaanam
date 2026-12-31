use std::path::{Component, Path, PathBuf};

use crate::schemes::{from_json, mix, parse_hex, slug, Rgb, Scheme};

const MAX_TEXT: usize = 1024 * 1024;
const MAX_SCHEMES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Vaanam,
    Iterm,
    Kitty,
    Ghostty,
    Alacritty,
    WindowsTerminal,
    Base16,
    Unknown,
}

fn cap_text(text: &str) -> &str {
    if text.len() <= MAX_TEXT {
        return text;
    }
    let mut end = MAX_TEXT;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn strip_line_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn json_kind(text: &str) -> Option<Kind> {
    let cleaned = strip_line_comments(text);
    let value: serde_json::Value = serde_json::from_str(&cleaned).ok()?;
    let obj = value.as_object()?;
    if obj.contains_key("schemes") {
        return Some(Kind::WindowsTerminal);
    }
    if obj.contains_key("palette") && obj.contains_key("foreground") {
        return Some(Kind::Vaanam);
    }
    if obj.contains_key("background")
        && obj.contains_key("foreground")
        && (obj.contains_key("black") || obj.contains_key("brightBlack"))
    {
        return Some(Kind::WindowsTerminal);
    }
    None
}

pub fn kind_of(text: &str) -> Kind {
    let text = cap_text(text);
    if let Some(k) = json_kind(text) {
        return k;
    }
    if text.contains("<key>Ansi 0 Color</key>") || text.contains("Ansi 0 Color") && text.contains("<plist") {
        return Kind::Iterm;
    }
    if text.contains("palette =") || text.contains("cursor-color =") {
        return Kind::Ghostty;
    }
    if text.lines().any(|l| {
        let t = l.trim();
        if let Some(eq) = t.find('=') {
            let key = t[..eq].trim();
            key == "palette" || key == "cursor-color"
        } else {
            false
        }
    }) {
        return Kind::Ghostty;
    }
    if text.contains("[colors")
        || text.contains("colors.primary")
        || text.lines().any(|l| l.trim() == "colors:")
    {
        return Kind::Alacritty;
    }
    if text.lines().any(|l| {
        let t = l.trim_start();
        let mut parts = t.split_whitespace();
        matches!(
            parts.next(),
            Some("foreground") | Some("background") | Some("cursor") | Some("color0")
        )
    }) || text.contains("## name:")
    {
        return Kind::Kitty;
    }
    if text.contains("base00") && text.contains("base05") {
        return Kind::Base16;
    }
    Kind::Unknown
}

fn file_stem_name(file_name: &str) -> String {
    let base = file_name
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(file_name);
    let stem = match base.rfind('.') {
        Some(pos) if pos > 0 => &base[..pos],
        _ => base,
    };
    if stem.is_empty() {
        "scheme".to_string()
    } else {
        stem.to_string()
    }
}

fn clean_text(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in s.chars() {
        if count >= max_chars {
            break;
        }
        if ch.is_control() {
            continue;
        }
        out.push(ch);
        count += 1;
    }
    out
}

fn make_scheme(
    name: String,
    source: &str,
    bg: Rgb,
    fg: Rgb,
    cursor: Option<Rgb>,
    pal: [Option<Rgb>; 16],
) -> Option<Scheme> {
    let mut palette = [bg; 16];
    for i in 1..=6 {
        palette[i] = pal[i]?;
    }
    palette[0] = pal[0].unwrap_or_else(|| mix(bg, fg, 0.10));
    palette[7] = pal[7].unwrap_or(fg);
    palette[8] = pal[8].unwrap_or_else(|| mix(bg, fg, 0.45));
    for i in 9..=14 {
        palette[i] = pal[i].unwrap_or(palette[i - 8]);
    }
    palette[15] = pal[15].unwrap_or(fg);

    let name = clean_text(&name, 60);
    let name = if name.is_empty() {
        "scheme".to_string()
    } else {
        name
    };
    let id = slug(&name);
    Some(Scheme {
        id,
        name,
        source: source.to_string(),
        fg,
        bg,
        cursor,
        palette,
        ground: None,
    })
}

fn parse_vaanam(text: &str, fallback: &str) -> Vec<Scheme> {
    match from_json(text) {
        Some(mut s) => {
            if s.name.is_empty() {
                s.name = fallback.to_string();
                s.id = slug(&s.name);
            }
            vec![s]
        }
        None => Vec::new(),
    }
}

struct ItermState {
    bg: Option<Rgb>,
    fg: Option<Rgb>,
    cursor: Option<Rgb>,
    palette: [Option<Rgb>; 16],
}

impl ItermState {
    fn new() -> Self {
        Self {
            bg: None,
            fg: None,
            cursor: None,
            palette: [None; 16],
        }
    }

    fn set_named(&mut self, name: &str, rgb: Rgb) {
        match name {
            "Background Color" => self.bg = Some(rgb),
            "Foreground Color" => self.fg = Some(rgb),
            "Cursor Color" => self.cursor = Some(rgb),
            _ => {
                if let Some(rest) = name.strip_prefix("Ansi ") {
                    if let Some(num) = rest.strip_suffix(" Color") {
                        if let Ok(idx) = num.trim().parse::<usize>() {
                            if idx < 16 {
                                self.palette[idx] = Some(rgb);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn parse_iterm(text: &str, fallback: &str) -> Vec<Scheme> {
    let mut state = ItermState::new();
    let mut current_name: Option<String> = None;
    let mut current_comp: [Option<u8>; 3] = [None; 3];
    let mut pending_comp: Option<usize> = None;

    let mut i = 0usize;
    while let Some(rel) = text[i..].find('<') {
        let start = i + rel;
        let Some(gt_rel) = text[start..].find('>') else {
            break;
        };
        let end = start + gt_rel;
        let tag = &text[start + 1..end];
        i = end + 1;

        if tag == "key" {
            let Some(close_rel) = text[i..].find("</key>") else {
                break;
            };
            let close = i + close_rel;
            let key_text = text[i..close].trim();
            i = close + 6;

            if key_text.ends_with(" Color") {
                if let Some(name) = current_name.take() {
                    if let (Some(r), Some(g), Some(b)) = (current_comp[0], current_comp[1], current_comp[2]) {
                        state.set_named(&name, [r, g, b]);
                    }
                }
                current_comp = [None; 3];
                pending_comp = None;
                if key_text.contains("(Dark)") || key_text.contains("(Light)") {
                    current_name = None;
                } else {
                    current_name = Some(key_text.to_string());
                }
            } else if key_text == "Red Component" {
                pending_comp = Some(0);
            } else if key_text == "Green Component" {
                pending_comp = Some(1);
            } else if key_text == "Blue Component" {
                pending_comp = Some(2);
            } else {
                pending_comp = None;
            }
        } else if tag == "real" || tag == "integer" {
            let close_tag = if tag == "real" { "</real>" } else { "</integer>" };
            let Some(close_rel) = text[i..].find(close_tag) else {
                break;
            };
            let close = i + close_rel;
            let num_text = text[i..close].trim();
            i = close + close_tag.len();
            if let Some(comp) = pending_comp.take() {
                if current_name.is_some() {
                    if let Ok(num) = num_text.parse::<f64>() {
                        if num.is_finite() {
                            let v = (num * 255.0).round().clamp(0.0, 255.0) as u8;
                            current_comp[comp] = Some(v);
                        }
                    }
                }
            }
        }
    }

    if let Some(name) = current_name.take() {
        if let (Some(r), Some(g), Some(b)) = (current_comp[0], current_comp[1], current_comp[2]) {
            state.set_named(&name, [r, g, b]);
        }
    }

    let Some(bg) = state.bg else {
        return Vec::new();
    };
    let Some(fg) = state.fg else {
        return Vec::new();
    };
    match make_scheme(fallback.to_string(), "your iTerm2 file", bg, fg, state.cursor, state.palette) {
        Some(s) => vec![s],
        None => Vec::new(),
    }
}

struct KittyState {
    name: Option<String>,
    bg: Option<Rgb>,
    fg: Option<Rgb>,
    cursor: Option<Rgb>,
    palette: [Option<Rgb>; 16],
}

impl KittyState {
    fn new() -> Self {
        Self {
            name: None,
            bg: None,
            fg: None,
            cursor: None,
            palette: [None; 16],
        }
    }

    fn apply_line(&mut self, line: &str) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(rest) = trimmed.strip_prefix("## name:") {
            let n = rest.trim();
            if !n.is_empty() {
                self.name = Some(n.to_string());
            }
            return;
        }
        if trimmed.starts_with('#') {
            return;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(key) = parts.next() else {
            return;
        };
        let Some(val) = parts.next() else {
            return;
        };
        let rgb = parse_hex(val);
        match key {
            "foreground" => self.fg = rgb,
            "background" => self.bg = rgb,
            "cursor" => self.cursor = rgb,
            _ => {
                if let Some(num) = key.strip_prefix("color") {
                    if let Ok(idx) = num.parse::<usize>() {
                        if idx < 16 {
                            self.palette[idx] = rgb;
                        }
                    }
                }
            }
        }
    }

    fn into_scheme(self, fallback: &str, source: &str) -> Option<Scheme> {
        let bg = self.bg?;
        let fg = self.fg?;
        let name = self.name.unwrap_or_else(|| fallback.to_string());
        make_scheme(name, source, bg, fg, self.cursor, self.palette)
    }
}

fn parse_kitty(text: &str, fallback: &str) -> Vec<Scheme> {
    let mut state = KittyState::new();
    for line in text.lines() {
        state.apply_line(line);
    }
    match state.into_scheme(fallback, "your kitty file") {
        Some(s) => vec![s],
        None => Vec::new(),
    }
}

fn parse_ghostty(text: &str, fallback: &str) -> Vec<Scheme> {
    let mut bg = None;
    let mut fg = None;
    let mut cursor = None;
    let mut palette: [Option<Rgb>; 16] = [None; 16];

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(eq) = trimmed.find('=') else {
            continue;
        };
        let key = trimmed[..eq].trim();
        let val = first_word(trimmed[eq + 1..].trim());
        match key {
            "background" => bg = parse_hex(val),
            "foreground" => fg = parse_hex(val),
            "cursor-color" => cursor = parse_hex(val),
            "palette" => {
                if let Some(eq2) = val.find('=') {
                    let idx_text = val[..eq2].trim();
                    let col_text = first_word(val[eq2 + 1..].trim());
                    if let Ok(idx) = idx_text.parse::<usize>() {
                        if idx < 16 {
                            palette[idx] = parse_hex(col_text);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let Some(bg) = bg else {
        return Vec::new();
    };
    let Some(fg) = fg else {
        return Vec::new();
    };
    match make_scheme(fallback.to_string(), "your Ghostty file", bg, fg, cursor, palette) {
        Some(s) => vec![s],
        None => Vec::new(),
    }
}

fn parse_alacritty(text: &str, fallback: &str) -> Vec<Scheme> {
    let mut bg = None;
    let mut fg = None;
    let mut cursor = None;
    let mut palette: [Option<Rgb>; 16] = [None; 16];
    let mut section = String::new();

    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if trimmed.ends_with(':') && !trimmed.contains(' ') {
            section = trimmed[..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if let Some(eq) = trimmed.find('=') {
            let (sec, key) = split_dotted(&section, trimmed[..eq].trim());
            let val = first_word(trimmed[eq + 1..].trim());
            let rgb = parse_hex(val);
            if sec == "colors.primary" || sec == "primary" {
                match key {
                    "background" => bg = rgb,
                    "foreground" => fg = rgb,
                    _ => {}
                }
            } else if sec == "colors.cursor" || sec == "cursor" {
                if key == "cursor" || key == "text" {
                    if key == "cursor" {
                        cursor = rgb;
                    }
                }
            } else if sec == "colors.normal" || sec == "normal" {
                if let Some(pos) = names.iter().position(|n| *n == key) {
                    palette[pos] = rgb;
                }
            } else if sec == "colors.bright" || sec == "bright" {
                if let Some(pos) = names.iter().position(|n| *n == key) {
                    palette[8 + pos] = rgb;
                }
            } else if sec == "colors" {
                if key == "normal" || key == "bright" {
                    parse_inline_table(val, key == "bright", &mut palette);
                }
            }
        } else if let Some(colon) = trimmed.find(':') {
            let (sec, key) = split_dotted(&section, trimmed[..colon].trim());
            let val = first_word(trimmed[colon + 1..].trim());
            let rgb = parse_hex(val);
            if sec == "colors.primary" || sec == "primary" {
                match key {
                    "background" => bg = rgb,
                    "foreground" => fg = rgb,
                    _ => {}
                }
            } else if sec == "colors.cursor" || sec == "cursor" {
                if key == "cursor" {
                    cursor = rgb;
                }
            } else if sec == "colors.normal" || sec == "normal" {
                if let Some(pos) = names.iter().position(|n| *n == key) {
                    palette[pos] = rgb;
                }
            } else if sec == "colors.bright" || sec == "bright" {
                if let Some(pos) = names.iter().position(|n| *n == key) {
                    palette[8 + pos] = rgb;
                }
            }
        }
    }

    let Some(bg) = bg else {
        return Vec::new();
    };
    let Some(fg) = fg else {
        return Vec::new();
    };
    match make_scheme(fallback.to_string(), "your Alacritty file", bg, fg, cursor, palette) {
        Some(s) => vec![s],
        None => Vec::new(),
    }
}

fn split_dotted<'a>(section: &'a str, key: &'a str) -> (String, &'a str) {
    if section.is_empty() {
        if let Some(dot) = key.rfind('.') {
            return (key[..dot].trim().to_string(), key[dot + 1..].trim());
        }
    }
    (section.to_string(), key)
}

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or("")
}

fn parse_inline_table(val: &str, bright: bool, palette: &mut [Option<Rgb>; 16]) {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    let inner = val.trim();
    let inner = inner.strip_prefix('{').unwrap_or(inner);
    let inner = inner.strip_suffix('}').unwrap_or(inner);
    for part in inner.split(',') {
        if let Some(eq) = part.find('=') {
            let key = part[..eq].trim();
            let v = part[eq + 1..].trim();
            if let Some(pos) = names.iter().position(|n| *n == key) {
                let idx = if bright { 8 + pos } else { pos };
                palette[idx] = parse_hex(v);
            }
        }
    }
}

fn parse_windows_terminal(text: &str, fallback: &str) -> Vec<Scheme> {
    let cleaned = strip_line_comments(text);
    let value: serde_json::Value = match serde_json::from_str(&cleaned) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    if let Some(arr) = value.get("schemes").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = windows_scheme_from_value(item, fallback) {
                out.push(s);
                if out.len() >= MAX_SCHEMES {
                    break;
                }
            }
        }
    } else if let Some(s) = windows_scheme_from_value(&value, fallback) {
        out.push(s);
    }
    out
}

fn windows_scheme_from_value(value: &serde_json::Value, fallback: &str) -> Option<Scheme> {
    let obj = value.as_object()?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| fallback.to_string());
    let bg = obj.get("background").and_then(|v| v.as_str()).and_then(parse_hex)?;
    let fg = obj.get("foreground").and_then(|v| v.as_str()).and_then(parse_hex)?;
    let cursor = obj.get("cursorColor").and_then(|v| v.as_str()).and_then(parse_hex);
    let mut palette: [Option<Rgb>; 16] = [None; 16];
    let keys = [
        "black", "red", "green", "yellow", "blue", "purple", "cyan", "white",
        "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue",
        "brightPurple", "brightCyan", "brightWhite",
    ];
    for (i, key) in keys.iter().enumerate() {
        if let Some(v) = obj.get(*key).and_then(|v| v.as_str()) {
            palette[i] = parse_hex(v);
        }
    }
    make_scheme(name, "your Windows Terminal file", bg, fg, cursor, palette)
}

fn parse_base16(text: &str, fallback: &str) -> Vec<Scheme> {
    let mut name: Option<String> = None;
    let mut base: [Option<Rgb>; 24] = [None; 24];
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(colon) = trimmed.find(':') else {
            continue;
        };
        let key = trimmed[..colon].trim().trim_matches('"').trim_matches('\'');
        let val = trimmed[colon + 1..].trim();
        if key == "scheme" || key == "name" {
            let n = val.trim_matches('"').trim_matches('\'');
            if !n.is_empty() {
                name = Some(n.to_string());
            }
            continue;
        }
        if let Some(rest) = key.strip_prefix("base") {
            if rest.len() == 2 {
                if let Ok(idx) = usize::from_str_radix(rest, 16) {
                    if idx < 24 {
                        base[idx] = parse_hex(val);
                    }
                }
            }
        }
    }

    let Some(bg) = base[0] else {
        return Vec::new();
    };
    let Some(fg) = base[5] else {
        return Vec::new();
    };
    let mut palette: [Option<Rgb>; 16] = [None; 16];
    palette[0] = Some(bg);
    palette[1] = base[8];
    palette[2] = base[11];
    palette[3] = base[10];
    palette[4] = base[13];
    palette[5] = base[14];
    palette[6] = base[12];
    palette[7] = base[5];
    palette[8] = base[3];
    palette[9] = base[8];
    palette[10] = base[11];
    palette[11] = base[10];
    palette[12] = base[13];
    palette[13] = base[14];
    palette[14] = base[12];
    palette[15] = base[7];

    if base[16].is_some() {
        palette[9] = base[12];
        palette[10] = base[14];
        palette[11] = base[13];
        palette[12] = base[16];
        palette[13] = base[17];
        palette[14] = base[15];
    }

    let name = name.unwrap_or_else(|| fallback.to_string());
    match make_scheme(name, "your base16 file", bg, fg, Some(fg), palette) {
        Some(s) => vec![s],
        None => Vec::new(),
    }
}

pub fn parse(text: &str, file_name: &str) -> Vec<Scheme> {
    let text = cap_text(text);
    let fallback = file_stem_name(file_name);
    let kind = kind_of(text);
    let mut out = match kind {
        Kind::Vaanam => parse_vaanam(text, &fallback),
        Kind::Iterm => parse_iterm(text, &fallback),
        Kind::Kitty => parse_kitty(text, &fallback),
        Kind::Ghostty => parse_ghostty(text, &fallback),
        Kind::Alacritty => parse_alacritty(text, &fallback),
        Kind::WindowsTerminal => parse_windows_terminal(text, &fallback),
        Kind::Base16 => parse_base16(text, &fallback),
        Kind::Unknown => Vec::new(),
    };
    out.truncate(MAX_SCHEMES);
    out
}

fn read_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TEXT as u64 {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&data);
    Some(cap_text(&text).to_string())
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn is_inside(home: &Path, path: &Path) -> bool {
    let home = normalize_path(home);
    let path = normalize_path(path);
    path.starts_with(&home)
}

fn has_parent_component(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

fn resolve_include(home: &Path, base_dir: &Path, inc: &str) -> Option<PathBuf> {
    let inc = inc.trim();
    if inc.is_empty() {
        return None;
    }
    let p = Path::new(inc);
    if has_parent_component(p) {
        return None;
    }
    let joined = if inc == "~" {
        home.to_path_buf()
    } else if let Some(rest) = inc.strip_prefix("~/") {
        home.join(rest)
    } else if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    };
    let joined = normalize_path(&joined);
    if !is_inside(home, &joined) {
        return None;
    }
    Some(joined)
}

fn process_kitty_file(
    path: &Path,
    home: &Path,
    state: &mut KittyState,
    depth: usize,
    include_count: &mut usize,
) {
    let Some(text) = read_text(path) else {
        return;
    };
    let base_dir = path.parent().unwrap_or(home);
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("include") {
            let is_word = rest.chars().next().map(|c| c.is_whitespace()).unwrap_or(false);
            if is_word && depth == 0 && *include_count < 10 {
                let inc = rest.trim();
                if let Some(inc_path) = resolve_include(home, base_dir, inc) {
                    *include_count += 1;
                    process_kitty_file(&inc_path, home, state, depth + 1, include_count);
                }
                continue;
            }
        }
        state.apply_line(line);
    }
}

fn from_home_kitty(home: &Path) -> Option<Scheme> {
    let path = home.join(".config/kitty/kitty.conf");
    if !path.is_file() {
        return None;
    }
    let mut state = KittyState::new();
    let mut count = 0usize;
    process_kitty_file(&path, home, &mut state, 0, &mut count);
    state.into_scheme("My kitty", "your kitty file")
}

fn from_home_ghostty(home: &Path) -> Option<Scheme> {
    let config_path = home.join(".config/ghostty/config");
    let text = read_text(&config_path)?;
    let mut theme_name: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("theme") {
            let rest = rest.trim_start();
            if let Some(eq) = rest.strip_prefix('=') {
                let val = eq.trim();
                if !val.is_empty() {
                    let chosen = if let Some(comma) = val.find(',') {
                        let after = val[comma + 1..].trim();
                        after.strip_prefix("dark:").unwrap_or(after).to_string()
                    } else {
                        val.to_string()
                    };
                    theme_name = Some(chosen);
                }
            }
        }
    }

    let mut combined = String::new();
    if let Some(name) = theme_name {
        if !name.is_empty() && !name.starts_with('.') && !name.contains('/') {
            let theme_path = home.join(".config/ghostty/themes").join(&name);
            if let Some(theme_text) = read_text(&theme_path) {
                combined.push_str(&theme_text);
                combined.push('\n');
            }
        }
    }
    combined.push_str(&text);
    let mut out = parse_ghostty(&combined, "My Ghostty");
    if let Some(s) = out.first_mut() {
        s.name = "My Ghostty".to_string();
        s.id = slug(&s.name);
        s.source = "your Ghostty file".to_string();
    }
    out.into_iter().next()
}

fn from_home_alacritty(home: &Path) -> Option<Scheme> {
    let candidates = [
        home.join(".config/alacritty/alacritty.toml"),
        home.join(".config/alacritty/alacritty.yml"),
    ];
    let mut main_path: Option<PathBuf> = None;
    for p in candidates {
        if p.is_file() {
            main_path = Some(p);
            break;
        }
    }
    let main_path = main_path?;
    let text = read_text(&main_path)?;
    let base_dir = main_path.parent().unwrap_or(home);
    let mut combined = String::new();
    let mut imports: Vec<String> = Vec::new();
    let mut in_import = false;
    let mut import_buf = String::new();
    let mut import_lines = 0usize;
    for line in text.lines() {
        let trimmed = line.trim();
        if in_import {
            import_buf.push(' ');
            import_buf.push_str(trimmed);
            import_lines += 1;
            if trimmed.contains(']') || import_lines >= 30 {
                collect_imports(&import_buf, &mut imports);
                import_buf.clear();
                in_import = false;
            }
            continue;
        }
        if let Some(eq) = trimmed.find('=') {
            let key = trimmed[..eq].trim();
            if key == "import" || key == "imports" {
                let val = trimmed[eq + 1..].trim();
                if val.contains('[') && !val.contains(']') {
                    import_buf.clear();
                    import_buf.push_str(val);
                    import_lines = 0;
                    in_import = true;
                } else {
                    collect_imports(val, &mut imports);
                }
            }
        }
    }
    if in_import {
        collect_imports(&import_buf, &mut imports);
    }
    let mut count = 0usize;
    for imp in imports {
        if count >= 10 {
            break;
        }
        let imp = imp.trim();
        if imp.is_empty() {
            continue;
        }
        let p = if let Some(rest) = imp.strip_prefix("~/") {
            home.join(rest)
        } else if Path::new(imp).is_absolute() {
            PathBuf::from(imp)
        } else {
            base_dir.join(imp)
        };
        let p = normalize_path(&p);
        if !is_inside(home, &p) {
            continue;
        }
        if let Some(t) = read_text(&p) {
            combined.push_str(&t);
            combined.push('\n');
            count += 1;
        }
    }
    combined.push_str(&text);
    let mut out = parse_alacritty(&combined, "My Alacritty");
    if let Some(s) = out.first_mut() {
        s.name = "My Alacritty".to_string();
        s.id = slug(&s.name);
        s.source = "your Alacritty file".to_string();
    }
    out.into_iter().next()
}

fn collect_imports(val: &str, out: &mut Vec<String>) {
    let mut s = val.trim();
    if let Some(rest) = s.strip_prefix('[') {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix(']') {
        s = rest;
    }
    for part in s.split(',') {
        let p = part.trim().trim_matches('"').trim_matches('\'');
        if !p.is_empty() {
            out.push(p.to_string());
        }
    }
}

pub fn from_home(home: &Path) -> Vec<Scheme> {
    let mut out = Vec::new();
    if let Some(s) = from_home_kitty(home) {
        out.push(s);
    }
    if let Some(s) = from_home_ghostty(home) {
        out.push(s);
    }
    if let Some(s) = from_home_alacritty(home) {
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_home() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("vaanam_schemeimport_{}_{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn iterm_sample() {
        let sample = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Ansi 0 Color</key><dict>
<key>Red Component</key><real>0.1</real>
<key>Green Component</key><real>0.2</real>
<key>Blue Component</key><real>0.3</real>
</dict>
<key>Ansi 1 Color</key><dict>
<key>Red Component</key><real>0.9</real>
<key>Green Component</key><real>0.1</real>
<key>Blue Component</key><real>0.1</real>
</dict>
<key>Ansi 2 Color</key><dict>
<key>Red Component</key><real>0.1</real>
<key>Green Component</key><real>0.9</real>
<key>Blue Component</key><real>0.1</real>
</dict>
<key>Ansi 3 Color</key><dict>
<key>Red Component</key><real>0.9</real>
<key>Green Component</key><real>0.9</real>
<key>Blue Component</key><real>0.1</real>
</dict>
<key>Ansi 4 Color</key><dict>
<key>Red Component</key><real>0.1</real>
<key>Green Component</key><real>0.1</real>
<key>Blue Component</key><real>0.9</real>
</dict>
<key>Ansi 5 Color</key><dict>
<key>Red Component</key><real>0.9</real>
<key>Green Component</key><real>0.1</real>
<key>Blue Component</key><real>0.9</real>
</dict>
<key>Ansi 6 Color</key><dict>
<key>Red Component</key><real>0.1</real>
<key>Green Component</key><real>0.9</real>
<key>Blue Component</key><real>0.9</real>
</dict>
<key>Background Color</key><dict>
<key>Red Component</key><real>0.0</real>
<key>Green Component</key><real>0.0</real>
<key>Blue Component</key><real>0.0</real>
</dict>
<key>Foreground Color</key><dict>
<key>Red Component</key><real>1.0</real>
<key>Green Component</key><real>1.0</real>
<key>Blue Component</key><real>1.0</real>
</dict>
<key>Cursor Color</key><dict>
<key>Red Component</key><real>1.0</real>
<key>Green Component</key><real>0.0</real>
<key>Blue Component</key><real>0.0</real>
</dict>
</dict></plist>"#;
        let v = parse(sample, "sample.itermcolors");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
        assert_eq!(s.cursor, Some([255, 0, 0]));
        assert_eq!(s.palette[1], [230, 26, 26]);
        assert_eq!(s.source.as_str(), "your iTerm2 file");
    }

    #[test]
    fn kitty_sample() {
        let sample = "## name: Foo\nforeground #ffffff\nbackground #000000\ncursor #ff0000\ncolor1 #ff0000\ncolor2 #00ff00\ncolor3 #ffff00\ncolor4 #0000ff\ncolor5 #ff00ff\ncolor6 #00ffff\n";
        let v = parse(sample, "x.conf");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.name.as_str(), "Foo");
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
        assert_eq!(s.cursor, Some([255, 0, 0]));
        assert_eq!(s.palette[1], [255, 0, 0]);
        assert_eq!(s.palette[0], [26, 26, 26]);
    }

    #[test]
    fn ghostty_sample() {
        let sample = "background = #101010\nforeground = #f0f0f0\ncursor-color = #00ff00\npalette = 1=#ff0000\npalette = 2=#00ff00\npalette = 3=#ffff00\npalette = 4=#0000ff\npalette = 5=#ff00ff\npalette = 6=#00ffff\n";
        let v = parse(sample, "config");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [16, 16, 16]);
        assert_eq!(s.fg, [240, 240, 240]);
        assert_eq!(s.cursor, Some([0, 255, 0]));
        assert_eq!(s.palette[1], [255, 0, 0]);
    }

    #[test]
    fn alacritty_sample() {
        let sample = "[colors.primary]\nbackground = \"#000000\"\nforeground = \"#ffffff\"\n[colors.normal]\nblack = \"#111111\"\nred = \"#ff0000\"\ngreen = \"#00ff00\"\nyellow = \"#ffff00\"\nblue = \"#0000ff\"\nmagenta = \"#ff00ff\"\ncyan = \"#00ffff\"\nwhite = \"#eeeeee\"\n[colors.cursor]\ncursor = \"#ff0000\"\n";
        let v = parse(sample, "alacritty.toml");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
        assert_eq!(s.cursor, Some([255, 0, 0]));
        assert_eq!(s.palette[1], [255, 0, 0]);
    }

    #[test]
    fn windows_sample() {
        let sample = r##"{"name":"Win","background":"#000000","foreground":"#ffffff","cursorColor":"#ff0000","black":"#111111","red":"#ff0000","green":"#00ff00","yellow":"#ffff00","blue":"#0000ff","purple":"#ff00ff","cyan":"#00ffff","white":"#eeeeee","brightBlack":"#222222","brightRed":"#ff2222","brightGreen":"#22ff22","brightYellow":"#ffff22","brightBlue":"#2222ff","brightPurple":"#ff22ff","brightCyan":"#22ffff","brightWhite":"#ffffff"}"##;
        let v = parse(sample, "settings.json");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.name.as_str(), "Win");
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.palette[1], [255, 0, 0]);
        assert_eq!(s.source.as_str(), "your Windows Terminal file");
    }

    #[test]
    fn base16_sample() {
        let sample = "scheme: Test\nbase00: \"000000\"\nbase05: \"ffffff\"\nbase08: \"ff0000\"\nbase0B: \"00ff00\"\nbase0A: \"ffff00\"\nbase0D: \"0000ff\"\nbase0E: \"ff00ff\"\nbase0C: \"00ffff\"\nbase03: \"333333\"\nbase07: \"eeeeee\"\n";
        let v = parse(sample, "base16.yaml");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.name.as_str(), "Test");
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
        assert_eq!(s.palette[1], [255, 0, 0]);
        assert_eq!(s.palette[2], [0, 255, 0]);
    }

    #[test]
    fn missing_colours_filled() {
        let sample = "foreground #ffffff\nbackground #000000\ncolor1 #ff0000\ncolor2 #00ff00\ncolor3 #ffff00\ncolor4 #0000ff\ncolor5 #ff00ff\ncolor6 #00ffff\n";
        let v = parse(sample, "x.conf");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.palette[0], [26, 26, 26]);
        assert_eq!(s.palette[7], [255, 255, 255]);
        assert_eq!(s.palette[8], [115, 115, 115]);
        assert_eq!(s.palette[9], [255, 0, 0]);
        assert_eq!(s.palette[15], [255, 255, 255]);
    }

    #[test]
    fn broken_inputs_do_not_panic() {
        let samples = [
            "",
            "தமிழ்",
            "😀😀😀",
            "foreground #ffffff\nbackground #000000\ncolor1 #ff0000\ncolor2 #00ff00\ncolor3 #ffff00\ncolor4 #0000ff\ncolor5 #ff00ff\ncolor6 #00ffff\n",
            &"a".repeat(2 * 1024 * 1024),
        ];
        for s in samples {
            let _ = parse(s, "x");
        }
        let cut = "foreground #ffffff\nbackground #000000\ncolor1 #ff0000\ncolor2 #00ff00\ncolor3 #ffff00\ncolor4 #0000ff\ncolor5 #ff00ff\ncolor6 #00ffff\n";
        for i in 0..cut.len() {
            if cut.is_char_boundary(i) {
                let _ = parse(&cut[..i], "x");
            }
        }
    }

    #[test]
    fn from_home_kitty_include() {
        let home = temp_home();
        let dir = home.join(".config/kitty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("theme.conf"), "foreground #ffffff\nbackground #000000\ncolor1 #ff0000\ncolor2 #00ff00\ncolor3 #ffff00\ncolor4 #0000ff\ncolor5 #ff00ff\ncolor6 #00ffff\n").unwrap();
        fs::write(dir.join("kitty.conf"), "include theme.conf\n").unwrap();
        let v = from_home(&home);
        assert!(v.iter().any(|s| s.name.as_str() == "My kitty"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn from_home_ghostty_theme() {
        let home = temp_home();
        let dir = home.join(".config/ghostty");
        fs::create_dir_all(dir.join("themes")).unwrap();
        fs::write(dir.join("themes/MyTheme"), "background = #000000\nforeground = #ffffff\npalette = 1=#ff0000\npalette = 2=#00ff00\npalette = 3=#ffff00\npalette = 4=#0000ff\npalette = 5=#ff00ff\npalette = 6=#00ffff\n").unwrap();
        fs::write(dir.join("config"), "theme = MyTheme\n").unwrap();
        let v = from_home(&home);
        assert!(v.iter().any(|s| s.name.as_str() == "My Ghostty"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn from_home_alacritty_import() {
        let home = temp_home();
        let dir = home.join(".config/alacritty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(home.join("theme.toml"), "[colors.primary]\nbackground = \"#000000\"\nforeground = \"#ffffff\"\n[colors.normal]\nblack = \"#111111\"\nred = \"#ff0000\"\ngreen = \"#00ff00\"\nyellow = \"#ffff00\"\nblue = \"#0000ff\"\nmagenta = \"#ff00ff\"\ncyan = \"#00ffff\"\nwhite = \"#eeeeee\"\n").unwrap();
        fs::write(dir.join("alacritty.toml"), "import = [\"~/theme.toml\"]\n").unwrap();
        let v = from_home(&home);
        assert!(v.iter().any(|s| s.name.as_str() == "My Alacritty"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn from_home_alacritty_multiline_import() {
        let home = temp_home();
        let dir = home.join(".config/alacritty");
        fs::create_dir_all(&dir).unwrap();
        fs::write(home.join("theme.toml"), "[colors.primary]\nbackground = \"#000000\"\nforeground = \"#ffffff\"\n[colors.normal]\nblack = \"#111111\"\nred = \"#ff0000\"\ngreen = \"#00ff00\"\nyellow = \"#ffff00\"\nblue = \"#0000ff\"\nmagenta = \"#ff00ff\"\ncyan = \"#00ffff\"\nwhite = \"#eeeeee\"\n").unwrap();
        fs::write(
            dir.join("alacritty.toml"),
            "import = [\n  \"~/theme.toml\",\n]\n",
        )
        .unwrap();
        let v = from_home(&home);
        assert!(v.iter().any(|s| s.name.as_str() == "My Alacritty"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn toml_trailing_comment() {
        let sample = "[colors.primary]\nbackground = \"#000000\" # dark\nforeground = \"#ffffff\" # light\n[colors.normal]\nblack = \"#111111\"\nred = \"#ff0000\"\ngreen = \"#00ff00\"\nyellow = \"#ffff00\"\nblue = \"#0000ff\"\nmagenta = \"#ff00ff\"\ncyan = \"#00ffff\"\nwhite = \"#eeeeee\"\n";
        let v = parse(sample, "alacritty.toml");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
    }

    #[test]
    fn ghostty_without_blanks() {
        let sample = "background=#101010\nforeground=#f0f0f0\ncursor-color=#00ff00\npalette=1=#ff0000\npalette=2=#00ff00\npalette=3=#ffff00\npalette=4=#0000ff\npalette=5=#ff00ff\npalette=6=#00ffff\n";
        assert_eq!(kind_of(sample), Kind::Ghostty);
        let v = parse(sample, "config");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [16, 16, 16]);
        assert_eq!(s.fg, [240, 240, 240]);
        assert_eq!(s.cursor, Some([0, 255, 0]));
        assert_eq!(s.palette[1], [255, 0, 0]);
    }

    #[test]
    fn dotted_keys_without_section() {
        let sample = "colors.primary.background = \"#000000\"\ncolors.primary.foreground = \"#ffffff\"\ncolors.normal.black = \"#111111\"\ncolors.normal.red = \"#ff0000\"\ncolors.normal.green = \"#00ff00\"\ncolors.normal.yellow = \"#ffff00\"\ncolors.normal.blue = \"#0000ff\"\ncolors.normal.magenta = \"#ff00ff\"\ncolors.normal.cyan = \"#00ffff\"\ncolors.normal.white = \"#eeeeee\"\n";
        assert_eq!(kind_of(sample), Kind::Alacritty);
        let v = parse(sample, "alacritty.toml");
        assert_eq!(v.len(), 1);
        let s = &v[0];
        assert_eq!(s.bg, [0, 0, 0]);
        assert_eq!(s.fg, [255, 255, 255]);
        assert_eq!(s.palette[1], [255, 0, 0]);
    }
}
