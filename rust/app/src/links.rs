//! Link detection in terminal text: URLs and file paths with optional line/column.
//! Pure logic, no GTK, no file system access.

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Url,
    File,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
    pub target: String,
    pub line: Option<u32>,
    pub col: Option<u32>,
}

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?:https?|ftp|file)://[^\s"'<>`]+"#).expect("url regex"))
}

fn py_file_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"File\s+"([^"]+)"\s*,\s*line\s+(\d+)"#).expect("py file regex")
    })
}

fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '~' | '+' | '@')
}

fn known_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "py"
            | "js"
            | "ts"
            | "tsx"
            | "go"
            | "c"
            | "h"
            | "cpp"
            | "java"
            | "rb"
            | "sh"
            | "md"
            | "toml"
            | "json"
            | "yaml"
            | "yml"
            | "txt"
            | "log"
            | "html"
            | "css"
    )
}

fn extension_of(path: &str) -> Option<&str> {
    let base = match path.rfind('/') {
        Some(i) => &path[i + 1..],
        None => path,
    };
    let dot = base.rfind('.')?;
    if dot == 0 {
        return None;
    }
    Some(&base[dot + 1..])
}

fn qualifies_as_file(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    if path.contains('/') {
        return true;
    }
    if let Some(ext) = extension_of(path) {
        if known_ext(ext) {
            return true;
        }
    }
    false
}

fn trim_url_tail(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        if let Some(last) = s.chars().last() {
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
                s = &s[..s.len() - last.len_utf8()];
                changed = true;
            } else if last == ')' {
                let opens = s.chars().filter(|&c| c == '(').count();
                let closes = s.chars().filter(|&c| c == ')').count();
                if closes > opens {
                    s = &s[..s.len() - 1];
                    changed = true;
                }
            } else if last == ']' {
                let opens = s.chars().filter(|&c| c == '[').count();
                let closes = s.chars().filter(|&c| c == ']').count();
                if closes > opens {
                    s = &s[..s.len() - 1];
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    s
}

fn overlaps(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

fn parse_line_col(line: &str, mut pos: usize) -> (Option<u32>, Option<u32>, usize) {
    let bytes = line.as_bytes();
    let mut line_no = None;
    let mut col_no = None;

    if pos < bytes.len() && bytes[pos] == b':' {
        let mut p = pos + 1;
        let start = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if p > start {
            if let Ok(n) = line[start..p].parse::<u32>() {
                line_no = Some(n);
                pos = p;
                if pos < bytes.len() && bytes[pos] == b':' {
                    let mut q = pos + 1;
                    let cstart = q;
                    while q < bytes.len() && bytes[q].is_ascii_digit() {
                        q += 1;
                    }
                    if q > cstart {
                        if let Ok(c) = line[cstart..q].parse::<u32>() {
                            col_no = Some(c);
                            pos = q;
                        }
                    }
                }
            }
        }
    }
    (line_no, col_no, pos)
}

#[allow(dead_code)]
pub fn find(line: &str) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    let mut covered: Vec<(usize, usize)> = Vec::new();

    // URLs first.
    for m in url_re().find_iter(line) {
        let trimmed = trim_url_tail(m.as_str());
        if trimmed.is_empty() {
            continue;
        }
        let start = m.start();
        let end = start + trimmed.len();
        links.push(Link {
            start,
            end,
            kind: Kind::Url,
            target: trimmed.to_string(),
            line: None,
            col: None,
        });
        covered.push((start, end));
    }

    // Python "File \"...\", line N" form.
    for caps in py_file_re().captures_iter(line) {
        if let (Some(path_m), Some(line_m)) = (caps.get(1), caps.get(2)) {
            let start = path_m.start();
            let end = path_m.end();
            if covered.iter().any(|&c| overlaps((start, end), c)) {
                continue;
            }
            let line_no = line_m.as_str().parse::<u32>().ok();
            links.push(Link {
                start,
                end,
                kind: Kind::File,
                target: path_m.as_str().to_string(),
                line: line_no,
                col: None,
            });
            covered.push((start, end));
        }
    }

    // Generic file paths.
    let mut i = 0;
    let bytes = line.as_bytes();
    while i < bytes.len() {
        let ch = match line[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        if !is_path_char(ch) {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        let mut j = i;
        while j < bytes.len() {
            let c = match line[j..].chars().next() {
                Some(c) => c,
                None => break,
            };
            if is_path_char(c) {
                j += c.len_utf8();
            } else {
                break;
            }
        }
        let mut end = j;
        // Keep a final "." or ".." path part; only sentence dots are cut.
        let last_part = match line[start..end].rfind('/') {
            Some(i) => &line[start + i + 1..end],
            None => &line[start..end],
        };
        if last_part != "." && last_part != ".." {
            while end > start && line[start..end].ends_with('.') {
                end -= 1;
            }
        }
        if end > start {
            let path = &line[start..end];
            if qualifies_as_file(path) {
                if !covered.iter().any(|&c| overlaps((start, end), c)) {
                    let (line_no, col_no, suffix_end) = parse_line_col(line, end);
                    let final_end = if line_no.is_some() { suffix_end } else { end };
                    links.push(Link {
                        start,
                        end: final_end,
                        kind: Kind::File,
                        target: path.to_string(),
                        line: line_no,
                        col: col_no,
                    });
                    covered.push((start, final_end));
                }
            }
        }
        i = j;
    }

    links.sort_by_key(|l| l.start);
    links
}

#[allow(dead_code)]
pub fn at(line: &str, byte_col: usize) -> Option<Link> {
    for l in find(line) {
        if l.start <= byte_col && byte_col < l.end {
            return Some(l);
        }
    }
    None
}

fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for comp in path.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." {
            if let Some(&last) = stack.last() {
                if last != ".." {
                    stack.pop();
                } else {
                    stack.push("..");
                }
            } else if !absolute {
                stack.push("..");
            }
        } else {
            stack.push(comp);
        }
    }
    let joined = stack.join("/");
    if absolute {
        if joined.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", joined)
        }
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

#[allow(dead_code)]
pub fn resolve(target: &str, cwd: &str, home: &str) -> String {
    let expanded = if target == "~" {
        home.to_string()
    } else if let Some(rest) = target.strip_prefix("~/") {
        format!("{}/{}", home, rest)
    } else {
        target.to_string()
    };
    let joined = if expanded.starts_with('/') {
        expanded
    } else {
        format!("{}/{}", cwd, expanded)
    };
    normalize_path(&joined)
}

fn editor_base(editor: &str) -> String {
    let base = editor.rsplit('/').next().unwrap_or(editor);
    base.to_ascii_lowercase()
}

#[allow(dead_code)]
pub fn open_argv(
    link: &Link,
    cwd: &str,
    home: &str,
    editor: Option<&str>,
    mac: bool,
) -> Vec<String> {
    match link.kind {
        Kind::Url => {
            let opener = if mac { "open" } else { "xdg-open" };
            vec![opener.to_string(), link.target.clone()]
        }
        Kind::File => {
            let path = resolve(&link.target, cwd, home);
            if let Some(ed) = editor {
                if !ed.is_empty() {
                    let base = editor_base(ed);
                    match base.as_str() {
                        "vi" | "vim" | "nvim" | "nano" | "emacs" => {
                            if let Some(ln) = link.line {
                                return vec![ed.to_string(), format!("+{}", ln), path];
                            }
                            return vec![ed.to_string(), path];
                        }
                        "hx" => {
                            if let Some(ln) = link.line {
                                return vec![ed.to_string(), format!("{}:{}", path, ln)];
                            }
                            return vec![ed.to_string(), path];
                        }
                        "code" | "codium" => {
                            if let Some(ln) = link.line {
                                let goto = match link.col {
                                    Some(c) => format!("{}:{}:{}", path, ln, c),
                                    None => format!("{}:{}", path, ln),
                                };
                                return vec![ed.to_string(), "--goto".to_string(), goto];
                            }
                            return vec![ed.to_string(), path];
                        }
                        _ => return vec![ed.to_string(), path],
                    }
                }
            }
            let opener = if mac { "open" } else { "xdg-open" };
            vec![opener.to_string(), path]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rust_error_link() {
        let links = find("error at src/main.rs:120:5: bad");
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(l.kind, Kind::File);
        assert_eq!(l.target, "src/main.rs");
        assert_eq!(l.line, Some(120));
        assert_eq!(l.col, Some(5));
        assert_eq!(&"error at src/main.rs:120:5: bad"[l.start..l.end], "src/main.rs:120:5");
    }

    #[test]
    fn test_url_trailing_comma() {
        let links = find("see https://example.com/a?b=1, ok");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].kind, Kind::Url);
        assert_eq!(links[0].target, "https://example.com/a?b=1");
    }

    #[test]
    fn test_nothing() {
        assert!(find("nothing here 1.2.3 at 10:30:15").is_empty());
    }

    #[test]
    fn test_at_inside_outside() {
        let line = "see https://example.com/a?b=1, ok";
        let links = find(line);
        let l = &links[0];
        assert_eq!(at(line, l.start), Some(l.clone()));
        assert_eq!(at(line, l.end - 1), Some(l.clone()));
        assert_eq!(at(line, l.end), None);
        assert_eq!(at(line, 0), None);
    }

    #[test]
    fn test_resolve_relative() {
        assert_eq!(resolve("../x.rs", "/home/u/p/src", "/home/u"), "/home/u/p/x.rs");
    }

    #[test]
    fn test_resolve_tilde() {
        assert_eq!(resolve("~/x.rs", "/home/u/p", "/home/u"), "/home/u/x.rs");
    }

    #[test]
    fn test_open_argv_vim() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("vim"), false);
        assert_eq!(argv, vec!["vim", "+120", "/home/u/p/src/main.rs"]);
    }

    #[test]
    fn test_open_argv_code() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("code"), false);
        assert_eq!(
            argv,
            vec!["code", "--goto", "/home/u/p/src/main.rs:120:5"]
        );
    }

    #[test]
    fn test_open_argv_no_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", None, false);
        assert_eq!(argv, vec!["xdg-open", "/home/u/p/src/main.rs"]);
    }

    #[test]
    fn test_open_argv_mac() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::Url,
            target: "https://example.com".into(),
            line: None,
            col: None,
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", None, true);
        assert_eq!(argv, vec!["open", "https://example.com"]);
    }

    #[test]
    fn test_tamil_before_url() {
        let line = "தமிழ் https://example.com/a";
        let links = find(line);
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(l.kind, Kind::Url);
        assert_eq!(l.target, "https://example.com/a");
        assert_eq!(&line[l.start..l.end], "https://example.com/a");
    }

    #[test]
    fn test_url_parens() {
        let links = find("(see https://a.b/c).");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "https://a.b/c");
    }

    #[test]
    fn test_url_parens_kept() {
        let links = find("https://en.wikipedia.org/wiki/Rust_(language)");
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0].target,
            "https://en.wikipedia.org/wiki/Rust_(language)"
        );
    }

    #[test]
    fn test_python_file_form() {
        let links = find("File \"x/y.py\", line 12");
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(l.kind, Kind::File);
        assert_eq!(l.target, "x/y.py");
        assert_eq!(l.line, Some(12));
        assert_eq!(l.col, None);
    }

    #[test]
    fn test_rust_arrow_form() {
        let links = find("--> src/main.rs:120:5");
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(l.kind, Kind::File);
        assert_eq!(l.target, "src/main.rs");
        assert_eq!(l.line, Some(120));
        assert_eq!(l.col, Some(5));
    }

    #[test]
    fn test_plain_word_not_link() {
        assert!(find("hello world").is_empty());
    }

    #[test]
    fn test_known_extension_without_slash() {
        let links = find("open foo.rs now");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "foo.rs");
    }

    #[test]
    fn test_www_not_link() {
        assert!(find("www.example.com").is_empty());
    }

    #[test]
    fn test_javascript_not_link() {
        assert!(find("javascript:alert(1)").is_empty());
    }

    #[test]
    fn test_hx_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("hx"), false);
        assert_eq!(argv, vec!["hx", "/home/u/p/src/main.rs:120"]);
    }

    #[test]
    fn test_nano_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("nano"), false);
        assert_eq!(argv, vec!["nano", "+120", "/home/u/p/src/main.rs"]);
    }

    #[test]
    fn test_emacs_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("emacs"), false);
        assert_eq!(argv, vec!["emacs", "+120", "/home/u/p/src/main.rs"]);
    }

    #[test]
    fn test_codium_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("codium"), false);
        assert_eq!(
            argv,
            vec!["codium", "--goto", "/home/u/p/src/main.rs:120:5"]
        );
    }

    #[test]
    fn test_other_editor() {
        let l = Link {
            start: 0,
            end: 10,
            kind: Kind::File,
            target: "src/main.rs".into(),
            line: Some(120),
            col: Some(5),
        };
        let argv = open_argv(&l, "/home/u/p", "/home/u", Some("ed"), false);
        assert_eq!(argv, vec!["ed", "/home/u/p/src/main.rs"]);
    }

    #[test]
    fn test_url_file_scheme() {
        let links = find("file:///home/u/x");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].kind, Kind::Url);
        assert_eq!(links[0].target, "file:///home/u/x");
    }

    #[test]
    fn test_ftp_scheme() {
        let links = find("ftp://example.com/x");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].kind, Kind::Url);
    }

    #[test]
    fn test_no_overlap_url_and_path() {
        let links = find("https://example.com/a.rs");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].kind, Kind::Url);
    }

    #[test]
    fn test_trailing_dot_trimmed() {
        let links = find("see foo.rs.");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "foo.rs");
        assert_eq!(&"see foo.rs."[links[0].start..links[0].end], "foo.rs");
    }

    #[test]
    fn test_path_dotdot_kept() {
        let links = find("cd src/..");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "src/..");
        assert_eq!(&"cd src/.."[links[0].start..links[0].end], "src/..");
    }

    #[test]
    fn test_parent_dotdot_kept() {
        let links = find("../..");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "../..");
    }

    #[test]
    fn test_path_dot_kept() {
        let links = find("cd src/.");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "src/.");
    }

    #[test]
    fn test_trailing_dots_trimmed() {
        let links = find("foo.rs...");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "foo.rs");
    }

    #[test]
    fn test_sentence_dot_trimmed() {
        let links = find("see foo.rs.");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "foo.rs");
    }

    #[test]
    fn test_line_only() {
        let links = find("foo.rs:120");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].line, Some(120));
        assert_eq!(links[0].col, None);
    }

    #[test]
    fn test_col_only_not_possible() {
        let links = find("foo.rs:abc");
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].line, None);
        assert_eq!(links[0].col, None);
    }

    #[test]
    fn test_resolve_absolute() {
        assert_eq!(resolve("/a/b/../c.rs", "/home/u", "/home/u"), "/a/c.rs");
    }

    #[test]
    fn test_resolve_dot() {
        assert_eq!(resolve("./x.rs", "/home/u/p", "/home/u"), "/home/u/p/x.rs");
    }

    #[test]
    fn test_resolve_tilde_alone() {
        assert_eq!(resolve("~", "/home/u/p", "/home/u"), "/home/u");
    }

    #[test]
    fn test_at_boundary() {
        let line = "foo.rs:120:5";
        let links = find(line);
        assert_eq!(links.len(), 1);
        let l = &links[0];
        assert_eq!(at(line, l.start), Some(l.clone()));
        assert_eq!(at(line, l.end - 1), Some(l.clone()));
        assert_eq!(at(line, l.end), None);
    }

    #[test]
    fn test_multiple_links() {
        let line = "see https://a.b and foo.rs:12";
        let links = find(line);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].kind, Kind::Url);
        assert_eq!(links[1].kind, Kind::File);
    }

    #[test]
    fn test_emoji_before_url() {
        let line = "😀 https://example.com/x";
        let links = find(line);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].target, "https://example.com/x");
        assert_eq!(&line[links[0].start..links[0].end], "https://example.com/x");
    }
}
