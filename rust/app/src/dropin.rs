//! Drop a file on the window, and guard a paste.
//! Pure helpers plus a small GTK drop target.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib::types::StaticType;
use gtk4::prelude::*;

use crate::decide::{decide_paste, Verdict};

/// One shell word for a path.
#[allow(dead_code)] // wired into the window later
pub fn quote(path: &str) -> String {
    if path.is_empty() {
        return "''".to_string();
    }
    let p = if path.starts_with('-') {
        format!("./{}", path)
    } else {
        path.to_string()
    };
    let tilde_ok = p == "~" || p.starts_with("~/");
    let safe = !p.starts_with('=')
        && (!p.starts_with('~') || tilde_ok)
        && p.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '.' | '/' | '~' | '+' | '@' | '%' | ':' | ',' | '=' | '-')
        });
    if safe {
        p
    } else {
        let mut out = String::with_capacity(p.len() + 2);
        out.push('\'');
        for c in p.chars() {
            if c == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(c);
            }
        }
        out.push('\'');
        out
    }
}

/// The text to insert for dropped paths.
#[allow(dead_code)] // wired into the window later
pub fn text_for(paths: &[(String, bool)], line: Option<&str>) -> String {
    let mut kept: Vec<&(String, bool)> = Vec::new();
    for p in paths {
        if p.0.chars().any(|c| c.is_control()) {
            continue;
        }
        kept.push(p);
        if kept.len() == 200 {
            break;
        }
    }
    if kept.is_empty() {
        return String::new();
    }
    if line == Some("") && kept.len() == 1 && kept[0].1 {
        return format!("cd {}", quote(&kept[0].0));
    }
    let joined = kept
        .iter()
        .map(|(p, _)| quote(p))
        .collect::<Vec<String>>()
        .join(" ");
    let prefix = match line {
        Some(l) if !l.is_empty() && !l.ends_with(' ') => " ",
        _ => "",
    };
    format!("{}{} ", prefix, joined)
}

/// Text (not files) dropped or pasted.
#[allow(dead_code)] // wired into the window later
pub fn clean_text(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if c == '\t' || c == '\n' || !c.is_control() {
            out.push(c);
        }
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

/// A drop target for files and text.
#[allow(dead_code)] // wired into the window later
pub enum Dropped {
    Files(Vec<(String, bool)>),
    Text(String),
}

/// Count of drags over the widget after one more enter.
fn hover_enter(n: u32) -> u32 {
    n.saturating_add(1)
}

/// Count after a leave, and whether the highlight must go.
fn hover_leave(n: u32) -> (u32, bool) {
    let n = n.saturating_sub(1);
    (n, n == 0)
}

/// Attach file and text drop targets to a widget.
#[allow(dead_code)] // wired into the window later
pub fn attach<W: gtk4::glib::object::IsA<gtk4::Widget>>(
    widget: &W,
    f: impl Fn(Dropped) + 'static,
) {
    let w: gtk4::Widget = widget.upcast_ref::<gtk4::Widget>().clone();
    let weak = w.downgrade();
    let cb: Rc<dyn Fn(Dropped)> = Rc::new(f);
    let hover = Rc::new(Cell::new(0u32));

    let files = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    {
        let w = weak.clone();
        let hover = hover.clone();
        files.connect_enter(move |_t, _x, _y| crate::crash::guard("enter", || {
            hover.set(hover_enter(hover.get()));
            if let Some(w) = w.upgrade() {
                w.add_css_class("vaanam-drop");
            }
            gdk::DragAction::COPY
        }).unwrap_or(gdk::DragAction::empty()));
    }
    {
        let w = weak.clone();
        let hover = hover.clone();
        files.connect_leave(move |_t| {
 crate::crash::guard("leave", || {
            let (n, remove) = hover_leave(hover.get());
            hover.set(n);
            if remove {
                if let Some(w) = w.upgrade() {
                    w.remove_css_class("vaanam-drop");
                }
            }
        });
});
    }
    {
        let w = weak.clone();
        let hover = hover.clone();
        let cb = cb.clone();
        files.connect_drop(move |_t, value, _x, _y| crate::crash::guard("drop", || {
            hover.set(0);
            if let Some(w) = w.upgrade() {
                w.remove_css_class("vaanam-drop");
            }
            if let Ok(list) = value.get::<gdk::FileList>() {
                let mut out = Vec::new();
                for file in list.files() {
                    if let Some(path) = file.path() {
                        let is_dir = std::fs::metadata(&path)
                            .map(|m| m.is_dir())
                            .unwrap_or(false);
                        out.push((path.to_string_lossy().into_owned(), is_dir));
                    }
                }
                if !out.is_empty() {
                    cb(Dropped::Files(out));
                }
            }
            true
        }).unwrap_or(false));
    }
    w.add_controller(files);

    let text = gtk4::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    {
        let w = weak.clone();
        let hover = hover.clone();
        text.connect_enter(move |_t, _x, _y| crate::crash::guard("enter", || {
            hover.set(hover_enter(hover.get()));
            if let Some(w) = w.upgrade() {
                w.add_css_class("vaanam-drop");
            }
            gdk::DragAction::COPY
        }).unwrap_or(gdk::DragAction::empty()));
    }
    {
        let w = weak.clone();
        let hover = hover.clone();
        text.connect_leave(move |_t| {
 crate::crash::guard("leave", || {
            let (n, remove) = hover_leave(hover.get());
            hover.set(n);
            if remove {
                if let Some(w) = w.upgrade() {
                    w.remove_css_class("vaanam-drop");
                }
            }
        });
});
    }
    {
        let w = weak.clone();
        let hover = hover.clone();
        let cb = cb.clone();
        text.connect_drop(move |_t, value, _x, _y| crate::crash::guard("drop", || {
            hover.set(0);
            if let Some(w) = w.upgrade() {
                w.remove_css_class("vaanam-drop");
            }
            if let Ok(s) = value.get::<String>() {
                let cleaned = clean_text(&s);
                if !cleaned.is_empty() {
                    cb(Dropped::Text(cleaned));
                }
            }
            true
        }).unwrap_or(false));
    }
    w.add_controller(text);
}

/// Result of the paste guard.
#[allow(dead_code)] // wired into the window later
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paste {
    Go,
    Hold(String),
}

/// Pure paste guard: hold the first risky paste for 8 seconds.
#[allow(dead_code)] // wired into the window later
pub struct PasteGuard {
    held: HashMap<String, i64>,
}

#[allow(dead_code)] // wired into the window later
impl PasteGuard {
    pub fn new() -> Self {
        Self {
            held: HashMap::new(),
        }
    }

    pub fn check(&mut self, text: &str, at_prompt: bool, now_ms: i64) -> Paste {
        let d = crate::crash::guard("paste check", || decide_paste(text, at_prompt))
            .unwrap_or_else(crate::decide::Decision::check_failed);
        if d.verdict == Verdict::Allow {
            return Paste::Go;
        }
        self.held.retain(|_, t| now_ms.saturating_sub(*t) <= 8000);
        if let Some(&t) = self.held.get(text) {
            if now_ms.saturating_sub(t) <= 8000 {
                return Paste::Go;
            }
        }
        self.held.insert(text.to_string(), now_ms);
        Paste::Hold(hold_message(&d, text))
    }
}

fn hold_message(d: &crate::decide::Decision, text: &str) -> String {
    if d.rule == "paste-multiline" {
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.last() == Some(&"") {
            lines.pop();
        }
        return format!(
            "{} LINES \u{00b7} THE FIRST RUNS AT ONCE \u{00b7} paste again to go on",
            lines.len()
        );
    }
    let reason = d.reason.to_uppercase();
    if reason.is_empty() {
        "PASTE AGAIN TO GO ON".to_string()
    } else if d.rule == "paste-risky" {
        format!("{} \u{00b7} PASTE AGAIN TO GO ON", reason)
    } else {
        format!("{} \u{00b7} paste again to go on", reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_plain() {
        assert_eq!(quote("/tmp/a.txt"), "/tmp/a.txt");
        assert_eq!(quote("src/main.rs"), "src/main.rs");
        assert_eq!(quote("a+b@c%d:e,f=g"), "a+b@c%d:e,f=g");
    }

    #[test]
    fn quote_space() {
        assert_eq!(quote("/tmp/a b.txt"), "'/tmp/a b.txt'");
    }

    #[test]
    fn quote_single_quote() {
        assert_eq!(quote("/tmp/it's"), "'/tmp/it'\\''s'");
    }

    #[test]
    fn quote_leading_dash() {
        assert_eq!(quote("-rf"), "./-rf");
        assert_eq!(quote("-a b"), "'./-a b'");
    }

    #[test]
    fn quote_umlaut() {
        assert_eq!(quote("/tmp/caf\u{00e9}"), "'/tmp/caf\u{00e9}'");
    }

    #[test]
    fn quote_tamil() {
        assert_eq!(
            quote("/tmp/\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}"),
            "'/tmp/\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}'"
        );
    }

    #[test]
    fn quote_empty() {
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn quote_equals_prefix() {
        assert_eq!(quote("=foo"), "'=foo'");
        assert_eq!(quote("=ls"), "'=ls'");
        assert_eq!(quote("a=b"), "a=b");
    }

    #[test]
    fn quote_tilde_prefix() {
        assert_eq!(quote("~"), "~");
        assert_eq!(quote("~/a"), "~/a");
        assert_eq!(quote("~x"), "'~x'");
        assert_eq!(quote("~user/a"), "'~user/a'");
    }

    #[test]
    fn text_for_one_file_empty_prompt() {
        let p = vec![("/tmp/a.txt".to_string(), false)];
        assert_eq!(text_for(&p, Some("")), "/tmp/a.txt ");
    }

    #[test]
    fn text_for_one_folder_empty_prompt() {
        let p = vec![("/tmp/dir".to_string(), true)];
        assert_eq!(text_for(&p, Some("")), "cd /tmp/dir");
    }

    #[test]
    fn text_for_two_folders_empty_prompt() {
        let p = vec![
            ("/tmp/a".to_string(), true),
            ("/tmp/b".to_string(), true),
        ];
        assert_eq!(text_for(&p, Some("")), "/tmp/a /tmp/b ");
    }

    #[test]
    fn text_for_prefix_rules() {
        let p = vec![("/tmp/a".to_string(), false)];
        assert_eq!(text_for(&p, Some("ls")), " /tmp/a ");
        assert_eq!(text_for(&p, Some("ls ")), "/tmp/a ");
        assert_eq!(text_for(&p, None), "/tmp/a ");
    }

    #[test]
    fn text_for_control_char_refused() {
        let p = vec![
            ("/tmp/a\nb".to_string(), false),
            ("/tmp/ok".to_string(), false),
        ];
        assert_eq!(text_for(&p, Some("")), "/tmp/ok ");
    }

    #[test]
    fn text_for_all_control_refused() {
        let p = vec![("/tmp/a\tb".to_string(), false)];
        assert_eq!(text_for(&p, Some("")), "");
    }

    #[test]
    fn text_for_limit_200() {
        let mut p = Vec::new();
        for i in 0..250 {
            p.push((format!("/tmp/f{}", i), false));
        }
        let out = text_for(&p, Some(""));
        assert_eq!(out.matches("/tmp/f").count(), 200);
    }

    #[test]
    fn clean_text_esc() {
        assert_eq!(clean_text("a\x1bb"), "ab");
    }

    #[test]
    fn clean_text_keeps_tab_and_newline() {
        assert_eq!(clean_text("a\tb\nc"), "a\tb\nc");
    }

    #[test]
    fn clean_text_one_trailing_newline() {
        assert_eq!(clean_text("a\n"), "a");
        assert_eq!(clean_text("a\n\n"), "a\n");
        assert_eq!(clean_text("\n"), "");
    }

    #[test]
    fn clean_text_cr_removed() {
        assert_eq!(clean_text("a\r\nb"), "a\nb");
    }

    #[test]
    fn guard_safe_goes() {
        let mut g = PasteGuard::new();
        assert_eq!(g.check("ls", true, 0), Paste::Go);
    }

    #[test]
    fn guard_risky_held_then_goes() {
        let mut g = PasteGuard::new();
        match g.check("rm -rf /", true, 0) {
            Paste::Hold(m) => {
                assert!(m.contains("PASTE AGAIN TO GO ON"));
                assert!(!m.contains("rm -rf"));
            }
            _ => panic!("expected hold"),
        }
        assert_eq!(g.check("rm -rf /", true, 1000), Paste::Go);
    }

    #[test]
    fn guard_timing_expires() {
        let mut g = PasteGuard::new();
        assert!(matches!(g.check("rm -rf /", true, 0), Paste::Hold(_)));
        assert!(matches!(g.check("rm -rf /", true, 8001), Paste::Hold(_)));
        assert_eq!(g.check("rm -rf /", true, 9000), Paste::Go);
    }

    #[test]
    fn guard_other_text_in_between() {
        let mut g = PasteGuard::new();
        assert!(matches!(g.check("rm -rf /", true, 0), Paste::Hold(_)));
        assert_eq!(g.check("ls", true, 1000), Paste::Go);
        assert_eq!(g.check("rm -rf /", true, 2000), Paste::Go);
    }

    #[test]
    fn guard_two_risky_texts() {
        let mut g = PasteGuard::new();
        assert!(matches!(g.check("rm -rf /", true, 0), Paste::Hold(_)));
        assert!(matches!(g.check("ls\npwd", true, 1000), Paste::Hold(_)));
        assert_eq!(g.check("rm -rf /", true, 2000), Paste::Go);
    }

    #[test]
    fn guard_multiline_message() {
        let mut g = PasteGuard::new();
        match g.check("a\nb\nc\nd\n", true, 0) {
            Paste::Hold(m) => {
                assert!(m.contains("4 LINES"));
                assert!(m.contains("THE FIRST RUNS AT ONCE"));
                assert!(m.contains("paste again to go on"));
            }
            _ => panic!("expected hold"),
        }
    }

    #[test]
    fn guard_control_message() {
        let mut g = PasteGuard::new();
        match g.check("a\x1bb", true, 0) {
            Paste::Hold(m) => {
                assert!(m.contains("CONTROL CHARACTER"));
                assert!(m.contains("paste again to go on"));
            }
            _ => panic!("expected hold"),
        }
    }

    #[test]
    fn guard_not_at_prompt_multiline_goes() {
        let mut g = PasteGuard::new();
        assert_eq!(g.check("a\nb", false, 0), Paste::Go);
    }

    #[test]
    fn hover_enter_counts_up() {
        assert_eq!(hover_enter(0), 1);
        assert_eq!(hover_enter(1), 2);
        assert_eq!(hover_enter(u32::MAX), u32::MAX);
    }

    #[test]
    fn hover_leave_removes_only_at_zero() {
        assert_eq!(hover_leave(1), (0, true));
        assert_eq!(hover_leave(2), (1, false));
        assert_eq!(hover_leave(0), (0, true));
    }
}
