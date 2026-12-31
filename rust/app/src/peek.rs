//! Peek: look at a file without opening it.
//! Pure logic for reading a small preview, plus a floating glass card.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

fn trace_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("VAANAM_TRACE_PEEK")
            .map(|v| v == "1")
            .unwrap_or(false)
    })
}

/// Print one trace line to stderr when `VAANAM_TRACE_PEEK=1`.
pub fn trace(msg: &str) {
    if trace_on() {
        eprintln!("PEEKTRACE {}", msg);
    }
}

use gtk4::gdk::prelude::PaintableExt;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, ContentFit, Grid, Label, Orientation, Picture};

#[allow(dead_code)] // used by the peek card and the script runner
#[derive(Debug, Clone, PartialEq)]
pub enum Look {
    Text {
        head: String,
        more: usize,
        truncated: bool,
    },
    Image,
    Folder {
        names: Vec<String>,
        total: usize,
    },
    Info(String),
}

#[allow(dead_code)] // built by look(), shown by PeekCard
#[derive(Debug, Clone, PartialEq)]
pub struct Peeked {
    pub path: String,
    pub name: String,
    pub size: String,
    pub age: String,
    pub look: Look,
}

#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_READ: usize = 65536;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_LINES: usize = 40;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_LINE_CHARS: usize = 160;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_FOLDER_NAMES: usize = 40;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_IMAGE_BYTES: u64 = 30 * 1024 * 1024;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_IMAGE_W: i32 = 420;
#[allow(dead_code)] // preview limits, read by look() and PeekCard::show()
const MAX_IMAGE_H: i32 = 300;

#[allow(dead_code)] // used by look() for the size column
fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{} B", bytes);
    }
    let units = ["KB", "MB", "GB", "TB", "PB"];
    let mut v = bytes as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{:.1} {}", v, units[i])
}

#[allow(dead_code)] // used by look() for the age column
fn format_age(mtime: i64, now: i64) -> String {
    let diff = now - mtime;
    if diff < 60 {
        return "just now".to_string();
    }
    if diff < 3600 {
        return format!("{} min ago", diff / 60);
    }
    if diff < 86400 {
        return format!("{} h ago", diff / 3600);
    }
    if diff < 86400 * 30 {
        return format!("{} d ago", diff / 86400);
    }
    if diff < 86400 * 365 {
        return format!("{} mo ago", diff / (86400 * 30));
    }
    format!("{} y ago", diff / (86400 * 365))
}

#[allow(dead_code)] // used by look() to name binary formats
fn magic_kind(buf: &[u8]) -> Option<&'static str> {
    if buf.starts_with(b"\x7fELF") {
        return Some("ELF program");
    }
    if buf.starts_with(b"\x1f\x8b") {
        return Some("gzip archive");
    }
    if buf.starts_with(b"%PDF") {
        return Some("PDF document");
    }
    if buf.starts_with(b"\xfe\xed\xfa\xce")
        || buf.starts_with(b"\xce\xfa\xed\xfe")
        || buf.starts_with(b"\xfe\xed\xfa\xcf")
        || buf.starts_with(b"\xcf\xfa\xed\xfe")
        || buf.starts_with(b"\xca\xfe\xba\xbe")
    {
        return Some("Mach-O program");
    }
    if buf.starts_with(b"SQLite format 3\0") {
        return Some("SQLite database");
    }
    if buf.starts_with(b"PK\x03\x04")
        || buf.starts_with(b"PK\x05\x06")
        || buf.starts_with(b"PK\x07\x08")
    {
        return Some("zip archive");
    }
    None
}

#[allow(dead_code)] // used by PeekCard::show and the tests
fn fit_size(tw: f64, th: f64, max_w: f64, max_h: f64) -> (i32, i32) {
    let tw = tw.max(1.0);
    let th = th.max(1.0);
    let scale = (max_w / tw).min(max_h / th).min(1.0);
    let pw = (tw * scale).round().max(1.0) as i32;
    let ph = (th * scale).round().max(1.0) as i32;
    (pw, ph)
}

#[allow(dead_code)] // used by look() to pick the image preview
fn is_image_ext(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => matches!(
            ext.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
        ),
        None => false,
    }
}

/// Secret files are not shown.
#[allow(dead_code)] // used by look() and by the tests
pub fn is_private(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    for comp in lower.split('/') {
        if comp == ".ssh" || comp == ".gnupg" || comp == "keychains" {
            return true;
        }
    }
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    if name.starts_with(".env") {
        return true;
    }
    if name.starts_with("id_") && !name.ends_with(".pub") {
        return true;
    }
    if name.ends_with(".pem") || name.ends_with(".key") || name.ends_with(".p12") {
        return true;
    }
    if name.ends_with(".keychain-db") || name.ends_with(".keychain") {
        return true;
    }
    if name == "auth.json" {
        return true;
    }
    if name.starts_with("credentials") {
        return true;
    }
    if name == ".netrc" || name == ".pgpass" {
        return true;
    }
    if name == ".htpasswd"
        || name == ".npmrc"
        || name == ".pypirc"
        || name == ".git-credentials"
        || name == "kubeconfig"
    {
        return true;
    }
    if lower == ".kube/config"
        || lower.ends_with("/.kube/config")
        || lower == ".aws/credentials"
        || lower.ends_with("/.aws/credentials")
        || lower == ".docker/config.json"
        || lower.ends_with("/.docker/config.json")
    {
        return true;
    }
    false
}

/// True when the path itself or the file it resolves to can hold secrets.
#[allow(dead_code)] // used by look() and by the tests
fn private_path(path: &Path) -> bool {
    if is_private(&path.to_string_lossy()) {
        return true;
    }
    match std::fs::canonicalize(path) {
        Ok(real) => is_private(&real.to_string_lossy()),
        Err(_) => false,
    }
}

/// Reads at most 64 KB of the file, never follows into devices, sockets or pipes.
#[allow(dead_code)] // called by the window when the pointer rests on a word
pub fn look(path: &Path, now: i64) -> Option<Peeked> {
    let meta = std::fs::metadata(path).ok()?;
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let size = format_size(meta.len());
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(now);
    let age = format_age(mtime, now);
    let path_str = path.to_string_lossy().to_string();

    if private_path(path) {
        return Some(Peeked {
            path: path_str,
            name,
            size,
            age,
            look: Look::Info("hidden: this file can hold secrets".to_string()),
        });
    }

    if meta.is_dir() {
        let mut entries: Vec<(bool, bool, String)> = Vec::new();
        let mut total = 0usize;
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                let hidden = n.starts_with('.');
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                entries.push((is_dir, hidden, n));
                total += 1;
            }
        }
        entries.sort_by(|a, b| {
            let ka = (a.1, !a.0, a.2.to_lowercase());
            let kb = (b.1, !b.0, b.2.to_lowercase());
            ka.cmp(&kb)
        });
        let names: Vec<String> = entries
            .iter()
            .take(MAX_FOLDER_NAMES)
            .map(|(is_dir, _, n)| {
                if *is_dir {
                    format!("{}/", n)
                } else {
                    n.clone()
                }
            })
            .collect();
        return Some(Peeked {
            path: path_str,
            name,
            size,
            age,
            look: Look::Folder { names, total },
        });
    }

    if !meta.is_file() {
        return None;
    }

    if is_image_ext(path) {
        return Some(Peeked {
            path: path_str,
            name,
            size,
            age,
            look: Look::Image,
        });
    }

    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; MAX_READ];
    let n = std::io::Read::read(&mut f, &mut buf).ok()?;
    buf.truncate(n);

    if let Some(kind) = magic_kind(&buf) {
        return Some(Peeked {
            path: path_str,
            name,
            size,
            age,
            look: Look::Info(kind.to_string()),
        });
    }

    if buf.contains(&0) {
        return Some(Peeked {
            path: path_str,
            name,
            size,
            age,
            look: Look::Info("binary file".to_string()),
        });
    }
    let text: String = match std::str::from_utf8(&buf) {
        Ok(s) => s.to_string(),
        Err(e) if e.error_len().is_none() => {
            let valid = e.valid_up_to();
            match std::str::from_utf8(&buf[..valid]) {
                Ok(s) => s.to_string(),
                Err(_) => {
                    return Some(Peeked {
                        path: path_str,
                        name,
                        size,
                        age,
                        look: Look::Info("binary file".to_string()),
                    });
                }
            }
        }
        Err(_) => {
            return Some(Peeked {
                path: path_str,
                name,
                size,
                age,
                look: Look::Info("binary file".to_string()),
            });
        }
    };
    let all_lines: Vec<&str> = text.lines().collect();
    let total_lines = all_lines.len();
    let head: String = all_lines
        .iter()
        .take(MAX_LINES)
        .map(|l| {
            let l = l.replace('\t', "    ");
            l.chars().take(MAX_LINE_CHARS).collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    let truncated = meta.len() > MAX_READ as u64;
    let more = if truncated {
        0
    } else {
        total_lines.saturating_sub(MAX_LINES)
    };
    Some(Peeked {
        path: path_str,
        name,
        size,
        age,
        look: Look::Text { head, more, truncated },
    })
}

#[allow(dead_code)] // used by clean_candidate()
fn strip_line_col(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut j = bytes.len();
    while j > 0 && bytes[j - 1].is_ascii_digit() {
        j -= 1;
    }
    if j == bytes.len() {
        return None;
    }
    if j == 0 || bytes[j - 1] != b':' {
        return None;
    }
    let mut end = j - 1;
    let mut m = end;
    while m > 0 && bytes[m - 1].is_ascii_digit() {
        m -= 1;
    }
    if m < end && m > 0 && bytes[m - 1] == b':' {
        end = m - 1;
    }
    Some(&s[..end])
}

#[allow(dead_code)] // used by candidates()
fn clean_candidate(s: &str) -> String {
    let mut t = s.trim();
    loop {
        let before = t;
        t = t.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
            )
        });
        t = t.trim_end_matches(|c: char| c == ':' || c == ',');
        if let Some(stripped) = strip_line_col(t) {
            t = stripped;
        }
        if t == before {
            break;
        }
    }
    t.to_string()
}

/// The word under a byte column of a terminal line that can be a file name.
#[allow(dead_code)] // called by the window on a pointer hover
pub fn candidates(line: &str, byte_col: usize) -> Vec<String> {
    if byte_col >= line.len() {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let mut start = i;
    while i < bytes.len() {
        if bytes[i] == b' ' || bytes[i] == b'\t' {
            let mut j = i;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            if j - i >= 2 {
                blocks.push((start, i));
                start = j;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    blocks.push((start, bytes.len()));

    let multi = blocks.len() > 1;
    let block = match blocks.iter().find(|(s, e)| *s <= byte_col && byte_col < *e) {
        Some(b) => *b,
        None => return Vec::new(),
    };

    let mut tokens: Vec<(usize, usize)> = Vec::new();
    let mut i = block.0;
    while i < block.1 {
        if bytes[i] == b' ' || bytes[i] == b'\t' {
            i += 1;
            continue;
        }
        let s = i;
        while i < block.1 && bytes[i] != b' ' && bytes[i] != b'\t' {
            i += 1;
        }
        tokens.push((s, i));
    }
    if tokens.is_empty() {
        return Vec::new();
    }

    let mut p = None;
    for (idx, &(s, e)) in tokens.iter().enumerate() {
        if s <= byte_col && byte_col < e {
            p = Some(idx);
            break;
        }
    }
    let p = match p {
        Some(p) => p,
        None => {
            let mut found = None;
            for (idx, &(_, e)) in tokens.iter().enumerate() {
                if e <= byte_col {
                    found = Some(idx);
                }
            }
            match found {
                Some(idx) => idx,
                None => return Vec::new(),
            }
        }
    };

    let mut spans: Vec<(usize, usize)> = Vec::new();
    for a in 0..=p {
        for b in p..tokens.len() {
            spans.push((a, b));
        }
    }
    spans.sort_by(|x, y| {
        let lx = x.1 - x.0;
        let ly = y.1 - y.0;
        lx.cmp(&ly).then(x.0.cmp(&y.0))
    });

    let mut out: Vec<String> = Vec::new();
    // A line with 2+ space columns (ls output) is a list of entries: the whole
    // column is the candidate. A plain line is a sentence: the token under the
    // cursor is the candidate, and wider spans are fallbacks.
    if multi {
        let cleaned = clean_candidate(&line[block.0..block.1]);
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    for (a, b) in spans {
        let s = tokens[a].0;
        let e = tokens[b].1;
        let raw = &line[s..e];
        let cleaned = clean_candidate(raw);
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
        }
    }
    if !multi {
        let cleaned = clean_candidate(&line[block.0..block.1]);
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
        }
    }
    if let Some(link) = crate::links::at(line, byte_col) {
        if !out.contains(&link.target) {
            out.insert(0, link.target);
        }
    }
    out
}

/// Scan the last rows above the prompt for a file name that exists.
/// Rows are in natural order (oldest first); the newest row is tried first,
/// and inside a row the word starts are tried from right to left. A file wins
/// over a folder; a folder is returned only when no file was found.
pub fn last_name(
    rows: &[&str],
    exists: &dyn Fn(&str) -> Option<bool>,
) -> Option<String> {
    let mut folder: Option<String> = None;
    for row in rows.iter().rev() {
        let bytes = row.as_bytes();
        let mut starts: Vec<usize> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b' ' && bytes[i] != b'\t' {
                if i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t' {
                    starts.push(i);
                }
            }
            i += 1;
        }
        for &s in starts.iter().rev() {
            for cand in candidates(row, s) {
                if let Some(is_dir) = exists(&cand) {
                    if !is_dir {
                        return Some(cand);
                    }
                    if folder.is_none() {
                        folder = Some(cand);
                    }
                }
            }
        }
    }
    folder
}

/// First candidate that exists, relative to cwd, `~` = home.
#[allow(dead_code)] // called by the window before look()
pub fn resolve(cands: &[String], cwd: &str, home: &str) -> Option<PathBuf> {
    for c in cands {
        if c.is_empty() {
            continue;
        }
        let expanded = if c == "~" {
            home.to_string()
        } else if let Some(rest) = c.strip_prefix("~/") {
            format!("{}/{}", home, rest)
        } else {
            c.clone()
        };
        let p = if expanded.starts_with('/') {
            PathBuf::from(&expanded)
        } else {
            PathBuf::from(cwd).join(&expanded)
        };
        if std::fs::metadata(&p).is_ok() {
            return Some(p);
        }
    }
    None
}

/// Pure placement used by show: returns (margin_start, margin_top).
#[allow(dead_code)] // called by PeekCard::show and the tests
pub fn place(x: f64, y: f64, card_w: i32, card_h: i32, w: i32, h: i32) -> (i32, i32) {
    let gap = 12.0;
    let margin = 12.0;
    let mut mx = x + gap;
    if mx + card_w as f64 > w as f64 - margin {
        mx = x - gap - card_w as f64;
    }
    if mx < margin {
        mx = margin;
    }
    let max_x = (w as f64 - card_w as f64 - margin).max(margin);
    if mx > max_x {
        mx = max_x;
    }
    let mut my = y + gap;
    if my + card_h as f64 > h as f64 - margin {
        my = y - gap - card_h as f64;
    }
    if my < margin {
        my = margin;
    }
    let max_y = (h as f64 - card_h as f64 - margin).max(margin);
    if my > max_y {
        my = max_y;
    }
    (mx as i32, my as i32)
}

#[allow(dead_code)] // loaded by PeekCard::new
const CSS: &str = r#"
.vaanam-peek {
    background-color: rgba(10, 14, 24, 0.94);
    border-radius: 14px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    padding: 12px;
    box-shadow: 0 8px 32px rgba(0, 0, 0, 0.5);
}
.vaanam-peek-name {
    font-weight: 700;
    color: #e8ecf4;
}
.vaanam-peek-meta {
    font-size: 9pt;
    color: rgba(232, 236, 244, 0.55);
}
.vaanam-peek-text {
    font-family: monospace;
    font-size: 9pt;
    color: #d8deea;
}
.vaanam-peek-folder {
    font-size: 9pt;
    color: #d8deea;
}
.vaanam-peek-info {
    font-size: 10pt;
    color: rgba(232, 236, 244, 0.75);
}
"#;

thread_local! {
    static CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

#[allow(dead_code)] // built by the window when the pointer rests on a word
pub struct PeekCard {
    root: GtkBox,
    name_label: Label,
    meta_label: Label,
    body: GtkBox,
    open: RefCell<bool>,
    kind: RefCell<String>,
    name: RefCell<String>,
    size: RefCell<String>,
    why: RefCell<String>,
    _css: gtk4::CssProvider,
}

#[allow(dead_code)] // see PeekCard
impl PeekCard {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("vaanam-peek");
        root.set_can_target(false);
        root.set_halign(Align::Start);
        root.set_valign(Align::Start);
        root.set_visible(false);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "File card");

        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.set_can_target(false);
        let name_label = Label::new(Some(""));
        name_label.add_css_class("vaanam-peek-name");
        name_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        name_label.set_max_width_chars(40);
        name_label.set_hexpand(true);
        name_label.set_xalign(0.0);
        let meta_label = Label::new(Some(""));
        meta_label.add_css_class("vaanam-peek-meta");
        meta_label.set_xalign(1.0);
        header.append(&name_label);
        header.append(&meta_label);

        let body = GtkBox::new(Orientation::Vertical, 6);
        body.set_can_target(false);

        root.append(&header);
        root.append(&body);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css, CSS);
        CSS_LOADED.with(|flag| {
            let mut loaded = flag.borrow_mut();
            if !*loaded {
                if let Some(display) = gtk4::gdk::Display::default() {
                    gtk4::style_context_add_provider_for_display(
                        &display,
                        &css,
                        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                    );
                }
                *loaded = true;
            }
        });

        Rc::new(PeekCard {
            root,
            name_label,
            meta_label,
            body,
            open: RefCell::new(false),
            kind: RefCell::new(String::new()),
            name: RefCell::new(String::new()),
            size: RefCell::new(String::new()),
            why: RefCell::new(String::new()),
            _css: css,
        })
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn show(&self, p: &Peeked, x: f64, y: f64, w: i32, h: i32) {
        trace("show");
        self.name_label.set_text(&p.name);
        self.meta_label.set_text(&format!("{} \u{00b7} {}", p.size, p.age));
        *self.name.borrow_mut() = p.name.clone();
        *self.size.borrow_mut() = p.size.clone();

        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }

        let mut known: Option<(i32, i32)> = None;
        let kind = match &p.look {
            Look::Text { head, more, truncated } => {
                let lbl = Label::new(Some(head));
                lbl.add_css_class("vaanam-peek-text");
                lbl.set_xalign(0.0);
                lbl.set_yalign(0.0);
                lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                lbl.set_max_width_chars(60);
                lbl.set_selectable(false);
                lbl.set_wrap(false);
                self.body.append(&lbl);
                if *truncated {
                    let m = Label::new(Some("\u{2026}"));
                    m.add_css_class("vaanam-peek-meta");
                    m.set_xalign(0.0);
                    self.body.append(&m);
                } else if *more > 0 {
                    let m = Label::new(Some(&format!("\u{2026} {} more lines", more)));
                    m.add_css_class("vaanam-peek-meta");
                    m.set_xalign(0.0);
                    self.body.append(&m);
                }
                "text"
            }
            Look::Image => {
                let bytes = std::fs::metadata(&p.path).map(|m| m.len()).unwrap_or(0);
                if bytes > MAX_IMAGE_BYTES {
                    let lbl = Label::new(Some("image too large"));
                    lbl.add_css_class("vaanam-peek-info");
                    lbl.set_xalign(0.0);
                    self.body.append(&lbl);
                    "info"
                } else {
                    match gtk4::gdk::Texture::from_filename(&p.path) {
                        Ok(tex) => {
                            let tw = tex.width().max(1) as f64;
                            let th = tex.height().max(1) as f64;
                            let (pw, ph) = fit_size(
                                tw,
                                th,
                                MAX_IMAGE_W as f64,
                                MAX_IMAGE_H as f64,
                            );
                            let snap = gtk4::Snapshot::new();
                            tex.snapshot(&snap, pw as f64, ph as f64);
                            let small = snap.to_paintable(Some(
                                &gtk4::graphene::Size::new(pw as f32, ph as f32),
                            ));
                            let pic = Picture::new();
                            pic.set_paintable(small.as_ref());
                            pic.set_content_fit(ContentFit::Contain);
                            pic.set_size_request(pw, ph);
                            pic.set_halign(Align::Center);
                            pic.set_hexpand(false);
                            pic.set_vexpand(false);
                            pic.set_can_shrink(true);
                            self.body.append(&pic);
                            known = Some((pw + 24, ph + 60));
                            "image"
                        }
                        Err(_) => {
                            let lbl = Label::new(Some("cannot load image"));
                            lbl.add_css_class("vaanam-peek-info");
                            lbl.set_xalign(0.0);
                            self.body.append(&lbl);
                            "info"
                        }
                    }
                }
            }
            Look::Folder { names, total } => {
                let grid = Grid::new();
                grid.set_column_spacing(12);
                grid.set_row_spacing(2);
                grid.set_can_target(false);
                for (i, n) in names.iter().enumerate() {
                    let lbl = Label::new(Some(n));
                    lbl.add_css_class("vaanam-peek-folder");
                    lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    lbl.set_max_width_chars(18);
                    lbl.set_xalign(0.0);
                    grid.attach(&lbl, (i % 3) as i32, (i / 3) as i32, 1, 1);
                }
                self.body.append(&grid);
                if *total > names.len() {
                    let m = Label::new(Some(&format!("\u{2026} {} more", total - names.len())));
                    m.add_css_class("vaanam-peek-meta");
                    m.set_xalign(0.0);
                    self.body.append(&m);
                }
                "folder"
            }
            Look::Info(s) => {
                let lbl = Label::new(Some(s));
                lbl.add_css_class("vaanam-peek-info");
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                lbl.set_max_width_chars(60);
                self.body.append(&lbl);
                "info"
            }
        };
        *self.kind.borrow_mut() = kind.to_string();

        let mut spoken = format!("{} {} {}", p.name, kind, p.size);
        if let Look::Text { head, .. } = &p.look {
            let first: String = head.chars().take(200).collect();
            if !first.is_empty() {
                spoken.push_str(". ");
                spoken.push_str(&first);
            }
        }
        crate::a11y::say(&self.root, &spoken, false);

        let (card_w, card_h) = match known {
            Some((cw, ch)) => (cw.min(520), ch.min(420)),
            None => {
                let (min_w, nat_w, _, _) = self.root.measure(Orientation::Horizontal, -1);
                let (min_h, nat_h, _, _) = self.root.measure(Orientation::Vertical, -1);
                (nat_w.max(min_w).min(520), nat_h.max(min_h).min(420))
            }
        };
        self.root.set_size_request(card_w, card_h);
        self.root.set_overflow(gtk4::Overflow::Hidden);
        let (mx, my) = place(x, y, card_w, card_h, w, h);
        self.root.set_margin_start(mx);
        self.root.set_margin_top(my);
        self.root.set_visible(true);
        *self.open.borrow_mut() = true;
    }

    pub fn hide(&self) {
        self.hide_because("call");
    }

    pub fn hide_because(&self, why: &'static str) {
        trace(&format!("hide {}", why));
        self.root.set_visible(false);
        *self.open.borrow_mut() = false;
        *self.why.borrow_mut() = why.to_string();
    }

    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    pub fn state_line(&self) -> String {
        format!(
            "PEEK open={} name={} kind={} size={} why={}",
            *self.open.borrow(),
            self.name.borrow(),
            self.kind.borrow(),
            self.size.borrow(),
            self.why.borrow()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "vaanam-peek-test-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_file(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let p = dir.join(name);
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(data).unwrap();
        p
    }

    #[test]
    fn test_text_small() {
        let d = tmpdir("text");
        let p = write_file(&d, "a.txt", b"hello\nworld\n");
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, more, truncated } => {
                assert_eq!(head, "hello\nworld");
                assert_eq!(more, 0);
                assert!(!truncated);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_text_tabs_and_long_line() {
        let d = tmpdir("tabs");
        let long = "x".repeat(200);
        let p = write_file(&d, "b.txt", format!("a\tb\n{}\n", long).as_bytes());
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, .. } => {
                assert!(head.starts_with("a    b\n"));
                assert!(head.lines().nth(1).unwrap().chars().count() == 160);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_text_more_lines() {
        let d = tmpdir("more");
        let mut s = String::new();
        for i in 0..50 {
            s.push_str(&format!("line {}\n", i));
        }
        let p = write_file(&d, "c.txt", s.as_bytes());
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, more, truncated } => {
                assert_eq!(head.lines().count(), 40);
                assert_eq!(more, 10);
                assert!(!truncated);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_empty_file() {
        let d = tmpdir("empty");
        let p = write_file(&d, "e.txt", b"");
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, more, truncated } => {
                assert_eq!(head, "");
                assert_eq!(more, 0);
                assert!(!truncated);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_folder_order() {
        let d = tmpdir("folder");
        std::fs::create_dir_all(d.join("zdir")).unwrap();
        std::fs::create_dir_all(d.join(".hdir")).unwrap();
        write_file(&d, "afile", b"x");
        write_file(&d, ".hfile", b"x");
        let r = look(&d, 1000).unwrap();
        match r.look {
            Look::Folder { names, total } => {
                assert_eq!(total, 4);
                assert_eq!(names[0], "zdir/");
                assert_eq!(names[1], "afile");
                assert_eq!(names[2], ".hdir/");
                assert_eq!(names[3], ".hfile");
            }
            _ => panic!("expected folder"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_elf() {
        let d = tmpdir("elf");
        let p = write_file(&d, "prog", b"\x7fELF\x02\x01\x01\x00");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("ELF program".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_gzip() {
        let d = tmpdir("gz");
        let p = write_file(&d, "a.gz", b"\x1f\x8b\x08\x00");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("gzip archive".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_pdf() {
        let d = tmpdir("pdf");
        let p = write_file(&d, "a.pdf", b"%PDF-1.7\n");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("PDF document".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_macho() {
        let d = tmpdir("macho");
        let p = write_file(&d, "a", b"\xcf\xfa\xed\xfe\x00\x00");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("Mach-O program".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_sqlite() {
        let d = tmpdir("sqlite");
        let p = write_file(&d, "a.db", b"SQLite format 3\0rest");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("SQLite database".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_zip() {
        let d = tmpdir("zip");
        let p = write_file(&d, "a.zip", b"PK\x03\x04rest");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("zip archive".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_binary_unknown() {
        let d = tmpdir("bin");
        let p = write_file(&d, "a.bin", b"\x00\x01\x02\x03");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Info("binary file".into()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_image_ext() {
        let d = tmpdir("img");
        let p = write_file(&d, "a.png", b"not really png");
        let r = look(&p, 1000).unwrap();
        assert_eq!(r.look, Look::Image);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_fit_size_small_kept() {
        assert_eq!(fit_size(100.0, 50.0, 420.0, 300.0), (100, 50));
    }

    #[test]
    fn test_fit_size_wide() {
        assert_eq!(fit_size(840.0, 300.0, 420.0, 300.0), (420, 150));
    }

    #[test]
    fn test_fit_size_tall() {
        assert_eq!(fit_size(300.0, 600.0, 420.0, 300.0), (150, 300));
    }

    #[test]
    fn test_fit_size_min_one() {
        assert_eq!(fit_size(0.0, 0.0, 420.0, 300.0), (1, 1));
    }

    #[test]
    fn test_missing_file() {
        let d = tmpdir("missing");
        assert!(look(&d.join("nope.txt"), 1000).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_fifo_refused() {
        let d = tmpdir("fifo");
        let p = d.join("pipe");
        let c = std::ffi::CString::new(p.to_string_lossy().as_bytes()).unwrap();
        unsafe {
            libc::mkfifo(c.as_ptr(), 0o600);
        }
        assert!(look(&p, 1000).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_private_names() {
        assert!(is_private("/home/u/.env"));
        assert!(is_private("/home/u/.env.local"));
        assert!(is_private("/home/u/id_rsa"));
        assert!(!is_private("/home/u/id_rsa.pub"));
        assert!(is_private("/home/u/key.pem"));
        assert!(is_private("/home/u/key.key"));
        assert!(is_private("/home/u/cert.p12"));
        assert!(is_private("/home/u/auth.json"));
        assert!(is_private("/home/u/credentials.json"));
        assert!(is_private("/home/u/.netrc"));
        assert!(is_private("/home/u/.pgpass"));
        assert!(is_private("/home/u/.ssh/config"));
        assert!(is_private("/home/u/.gnupg/pubring.kbx"));
        assert!(!is_private("/home/u/notes.txt"));
    }

    #[test]
    fn test_private_more_names() {
        assert!(is_private("/home/u/Library/Keychains/login.keychain-db"));
        assert!(is_private("/home/u/Keychains/x"));
        assert!(is_private("/home/u/login.keychain"));
        assert!(is_private("/home/u/.htpasswd"));
        assert!(is_private("/home/u/.npmrc"));
        assert!(is_private("/home/u/.pypirc"));
        assert!(is_private("/home/u/.git-credentials"));
        assert!(is_private("/home/u/kubeconfig"));
        assert!(is_private("/home/u/.kube/config"));
        assert!(is_private("/home/u/.aws/credentials"));
        assert!(is_private("/home/u/.docker/config.json"));
        assert!(!is_private("/home/u/.kube/other"));
        assert!(!is_private("/home/u/.aws/config"));
        assert!(!is_private("/home/u/.docker/other.json"));
    }

    #[test]
    fn test_private_look() {
        let d = tmpdir("priv");
        let p = write_file(&d, ".env", b"SECRET=1\n");
        let r = look(&p, 1000).unwrap();
        assert_eq!(
            r.look,
            Look::Info("hidden: this file can hold secrets".into())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_candidates_plain() {
        let line = "cat src/main.rs";
        let c = candidates(line, 6);
        assert_eq!(c[0], "src/main.rs");
    }

    #[test]
    fn test_candidates_line_col() {
        let line = "error at src/main.rs:12:5: bad";
        let c = candidates(line, 12);
        assert_eq!(c[0], "src/main.rs");
    }

    #[test]
    fn test_candidates_quotes() {
        let line = "open \"foo bar.txt\" now";
        let c = candidates(line, 8);
        assert!(c.iter().any(|x| x == "foo bar.txt"));
    }

    #[test]
    fn test_candidates_ls_columns() {
        let line = "a.txt   b.txt   c.txt";
        let c = candidates(line, 10);
        assert_eq!(c[0], "b.txt");
    }

    #[test]
    fn test_candidates_ls_space_name() {
        let line = "my file.txt   other.txt";
        let c = candidates(line, 4);
        assert_eq!(c[0], "my file.txt");
    }

    #[test]
    fn test_candidates_brackets() {
        let line = "see (foo.rs) here";
        let c = candidates(line, 6);
        assert_eq!(c[0], "foo.rs");
    }

    #[test]
    fn test_resolve_relative() {
        let d = tmpdir("resolve");
        write_file(&d, "x.txt", b"hi");
        let c = vec!["nope.txt".to_string(), "x.txt".to_string()];
        let r = resolve(&c, d.to_str().unwrap(), "/home/u");
        assert!(r.is_some());
        assert!(r.unwrap().ends_with("x.txt"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_resolve_tilde() {
        let d = tmpdir("tilde");
        write_file(&d, "y.txt", b"hi");
        let c = vec!["~/y.txt".to_string()];
        let r = resolve(&c, "/tmp", d.to_str().unwrap());
        assert!(r.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn test_place_below_right() {
        let (mx, my) = place(100.0, 100.0, 200, 150, 1000, 800);
        assert_eq!(mx, 112);
        assert_eq!(my, 112);
    }

    #[test]
    fn test_place_flip_left() {
        let (mx, _) = place(900.0, 100.0, 200, 150, 1000, 800);
        assert_eq!(mx, 900 - 12 - 200);
    }

    #[test]
    fn test_place_flip_up() {
        let (_, my) = place(100.0, 700.0, 200, 150, 1000, 800);
        assert_eq!(my, 700 - 12 - 150);
    }

    #[test]
    fn test_place_clamp_margin() {
        let (mx, my) = place(0.0, 0.0, 200, 150, 1000, 800);
        assert!(mx >= 12);
        assert!(my >= 12);
    }

    #[test]
    fn test_place_bottom_right_corner() {
        let (mx, my) = place(990.0, 790.0, 200, 150, 1000, 800);
        assert!(mx >= 12 && mx + 200 <= 1000 - 12);
        assert!(my >= 12 && my + 150 <= 800 - 12);
    }

    #[test]
    fn last_name_prefers_file_over_folder() {
        let rows = ["star.png  my notes.txt  dl.sh  proj"];
        let exists = |n: &str| match n {
            "star.png" => Some(false),
            "my notes.txt" => Some(false),
            "dl.sh" => Some(false),
            "proj" => Some(true),
            _ => None,
        };
        assert_eq!(last_name(&rows, &exists).as_deref(), Some("dl.sh"));
    }

    #[test]
    fn last_name_quoted_name() {
        let rows = ["'my notes.txt'"];
        let exists = |n: &str| match n {
            "my notes.txt" => Some(false),
            _ => None,
        };
        assert_eq!(last_name(&rows, &exists).as_deref(), Some("my notes.txt"));
    }

    #[test]
    fn last_name_folder_fallback() {
        let rows = ["proj"];
        let exists = |n: &str| match n {
            "proj" => Some(true),
            _ => None,
        };
        assert_eq!(last_name(&rows, &exists).as_deref(), Some("proj"));
    }

    #[test]
    fn last_name_newest_row_first() {
        let rows = ["old.txt", "new.txt"];
        let exists = |n: &str| match n {
            "old.txt" | "new.txt" => Some(false),
            _ => None,
        };
        assert_eq!(last_name(&rows, &exists).as_deref(), Some("new.txt"));
    }

    #[test]
    fn last_name_none() {
        let rows = ["nothing here"];
        let exists = |_n: &str| None;
        assert_eq!(last_name(&rows, &exists), None);
    }

    #[test]
    fn symlink_to_secret_is_hidden() {
        let d = tmpdir("symlink");
        let secret_dir = d.join(".ssh");
        std::fs::create_dir_all(&secret_dir).unwrap();
        let secret = secret_dir.join("id_rsa");
        std::fs::write(&secret, b"PRIVATE KEY\n").unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let r = look(&link, 1000).unwrap();
        assert_eq!(
            r.look,
            Look::Info("hidden: this file can hold secrets".into())
        );
        let dir_link = d.join("dirlink");
        std::os::unix::fs::symlink(&secret_dir, &dir_link).unwrap();
        let r2 = look(&dir_link, 1000).unwrap();
        assert_eq!(
            r2.look,
            Look::Info("hidden: this file can hold secrets".into())
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn utf8_cut_at_buffer_end_is_text() {
        let d = tmpdir("utf8cut");
        let mut data = vec![b'a'; MAX_READ - 1];
        data.extend_from_slice("\u{00e9}".as_bytes());
        let p = write_file(&d, "u.txt", &data);
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, truncated, .. } => {
                assert!(head.starts_with("aaa"));
                assert!(truncated);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn large_file_more_is_zero_and_truncated() {
        let d = tmpdir("large");
        let mut data = Vec::new();
        // 5000 short lines are only ~42 KB, below MAX_READ, so the file was
        // never truncated. Use enough lines to exceed MAX_READ (64 KB).
        for i in 0..12000 {
            data.extend_from_slice(format!("line {}\n", i).as_bytes());
        }
        let p = write_file(&d, "big.txt", &data);
        let r = look(&p, 1000).unwrap();
        match r.look {
            Look::Text { head, more, truncated } => {
                assert_eq!(head.lines().count(), 40);
                assert_eq!(more, 0);
                assert!(truncated);
            }
            _ => panic!("expected text"),
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn candidates_leading_spaces_not_columns() {
        let line = "  hello world";
        let c = candidates(line, 4);
        assert_eq!(c[0], "hello");
    }
}
