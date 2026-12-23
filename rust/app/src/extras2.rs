//! extras2.rs: lens, expected time, project tasks, snippets.
//! Part of the window: works on the `State` of main.rs.

use super::*;

use std::path::Path;

use vte4::prelude::*;

use crate::lens;
use crate::omni;
use crate::projscan;
use crate::snippets;

fn read_limited(path: &Path, max: usize) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let len = meta.len() as usize;
    if len > max {
        let bytes = std::fs::read(path).ok()?;
        let cut = bytes.len().min(max);
        return String::from_utf8_lossy(&bytes[..cut]).to_string().into();
    }
    std::fs::read_to_string(path).ok()
}

fn find_git_root(cwd: &str) -> Option<std::path::PathBuf> {
    let mut dir = Path::new(cwd);
    loop {
        if dir.join(".git").exists() {
            return Some(dir.to_path_buf());
        }
        match dir.parent() {
            Some(p) if p != dir => dir = p,
            _ => return None,
        }
    }
}

fn project_tasks_inner(cwd: &str) -> Vec<omni::Entry> {
    if cwd.is_empty() {
        return Vec::new();
    }
    let wanted = projscan::wanted_files();
    let git_root = find_git_root(cwd);
    let mut names: Vec<&str> = Vec::new();
    let mut texts: Vec<(&str, &str)> = Vec::new();
    let mut owned: Vec<(String, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for w in &wanted {
        let mut found = false;
        let cwd_path = Path::new(cwd).join(w);
        if let Some(text) = read_limited(&cwd_path, 256 * 1024) {
            found = true;
            if seen.insert((*w).to_string()) {
                names.push(w);
                owned.push(((*w).to_string(), text));
            }
        }
        if let Some(root) = &git_root {
            let root_path = root.join(w);
            if root_path != cwd_path {
                if let Some(text) = read_limited(&root_path, 256 * 1024) {
                    found = true;
                    if seen.insert((*w).to_string()) {
                        names.push(w);
                        owned.push(((*w).to_string(), text));
                    }
                }
            }
        }
        let _ = found;
    }
    if let Some(root) = &git_root {
        let head = root.join(".git").join("HEAD");
        if let Some(text) = read_limited(&head, 256 * 1024) {
            if seen.insert(".git/HEAD".to_string()) {
                names.push(".git/HEAD");
                owned.push((".git/HEAD".to_string(), text));
            }
        }
        if !seen.contains(".git") {
            names.push(".git");
        }
    }
    for (n, t) in &owned {
        texts.push((n.as_str(), t.as_str()));
    }
    let p = projscan::scan(&names, &texts);
    let mut out = Vec::new();
    if let Some(cmd) = p.test {
        out.push(omni::Entry {
            what: omni::What::Task,
            id: cmd.clone(),
            title: "test".to_string(),
            detail: cmd,
            t: 0,
            uses: 0,
        });
    }
    if let Some(cmd) = p.build {
        out.push(omni::Entry {
            what: omni::What::Task,
            id: cmd.clone(),
            title: "build".to_string(),
            detail: cmd,
            t: 0,
            uses: 0,
        });
    }
    if let Some(cmd) = p.run {
        out.push(omni::Entry {
            what: omni::What::Task,
            id: cmd.clone(),
            title: "run".to_string(),
            detail: cmd,
            t: 0,
            uses: 0,
        });
    }
    if p.kinds.contains(&"rust") {
        out.push(omni::Entry {
            what: omni::What::Task,
            id: "cargo clippy".to_string(),
            title: "lint".to_string(),
            detail: "cargo clippy".to_string(),
            t: 0,
            uses: 0,
        });
    }
    out.truncate(4);
    out
}

pub fn project_tasks(state: &Rc<RefCell<State>>) -> Vec<omni::Entry> {
    let cwd = match active_term(state).and_then(|t| t.cwd()) {
        Some(c) => c,
        None => return Vec::new(),
    };
    project_tasks_inner(&cwd)
}

fn snippets_path() -> std::path::PathBuf {
    config_dir_path().join("snippets.json")
}

pub fn snippet_entries() -> Vec<omni::Entry> {
    let path = snippets_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let list = snippets::parse(&text);
    let mut out = Vec::new();
    for s in list {
        out.push(omni::Entry {
            what: omni::What::Snippet,
            id: s.text.clone(),
            title: s.name.clone(),
            detail: s.note.clone(),
            t: 0,
            uses: 0,
        });
    }
    out
}

fn first_blank_index(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i > 0 && bytes[i - 1] == b'$' {
                i += 1;
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                i += 2;
                continue;
            }
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                j += 1;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j < bytes.len() && (bytes[j] == b'}' || bytes[j] == b':') {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

pub fn take_snippet(state: &Rc<RefCell<State>>, text: &str) {
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let blanks = snippets::blanks(text);
    if blanks.is_empty() {
        term.set_prompt_text(text);
        crate::focus_focus_terminal(state);
        return;
    }
    if let Some(idx) = first_blank_index(text) {
        let prefix = &text[..idx];
        let rest = &text[idx..];
        let simple = !rest.contains('\n') && rest.chars().count() <= 200;
        if simple {
            term.set_prompt_text(prefix);
            term.ghost().set_offer(Some(crate::ghost::Offer {
                command: rest.to_string(),
                hint: "\u{21e5} fill".to_string(),
                fix: false,
            }));
        } else {
            term.set_prompt_text(text);
        }
    } else {
        term.set_prompt_text(text);
    }
    crate::focus_focus_terminal(state);
}

pub fn save_snippet(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO COMMAND TO SAVE", 2500);
            return;
        }
    };
    let line = match term.log().last() {
        Some(r) => r.line.clone(),
        None => {
            toast(state, "NO COMMAND TO SAVE", 2500);
            return;
        }
    };
    if crate::history::is_secret_line(&line) {
        toast(state, "SECRET LINE NOT SAVED", 2500);
        return;
    }
    let path = snippets_path();
    let mut list = match std::fs::read_to_string(&path) {
        Ok(t) => snippets::parse(&t),
        Err(_) => Vec::new(),
    };
    let snip = snippets::from_history_line(&line);
    list.push(snip);
    let text = snippets::to_json(&list);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match crate::config::write_private(&path, &text) {
        Ok(()) => toast(state, "SAVED AS SNIPPET", 2500),
        Err(e) => {
            eprintln!("vaanam-rs: save snippet: {}", e);
            toast(state, "COULD NOT SAVE THE SNIPPET", 2500);
        }
    }
}

pub fn open_lens(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO TABLE IN THIS OUTPUT", 2500);
            return;
        }
    };
    let selection = term
        .widget()
        .text_selected(vte4::Format::Text)
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty());
    let output = match selection {
        Some(s) => s,
        None => term.last_output().unwrap_or_default(),
    };
    if output.trim().is_empty() {
        toast(state, "NO TABLE IN THIS OUTPUT", 2500);
        return;
    }
    let command = term
        .log()
        .last()
        .map(|r| r.line.clone())
        .unwrap_or_default();
    let view = match lens::look(&command, &output) {
        Some(v) => v,
        None => {
            toast(state, "NO TABLE IN THIS OUTPUT", 2500);
            return;
        }
    };
    let lv = state.borrow().lens.clone();
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    lv.open(&command, view, w, h);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_blank_finds_simple() {
        assert_eq!(first_blank_index("echo {name}"), Some(5));
        assert_eq!(first_blank_index("echo {name:def}"), Some(5));
        assert_eq!(first_blank_index("echo {{x}}"), None);
        assert_eq!(first_blank_index("echo ${HOME}"), None);
        assert_eq!(first_blank_index("echo {1..5}"), None);
    }

    #[test]
    fn first_blank_skips_double_brace() {
        assert_eq!(first_blank_index("{{a}} {b}"), Some(6));
    }

    #[test]
    fn project_tasks_empty_cwd() {
        assert!(project_tasks_inner("").is_empty());
    }

    #[test]
    fn project_tasks_rust() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-extras2-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let tasks = project_tasks_inner(dir.to_str().unwrap());
        assert!(tasks.iter().any(|t| t.title == "test"));
        assert!(tasks.iter().any(|t| t.title == "build"));
        assert!(tasks.iter().any(|t| t.title == "run"));
        assert!(tasks.iter().any(|t| t.title == "lint"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
