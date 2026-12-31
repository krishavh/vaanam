use std::path::{Path, PathBuf};

/// The folder: `<runtime>/vaanam-view` when `runtime` ($XDG_RUNTIME_DIR) is an absolute path,
/// else `<data>/vaanam/view` ($XDG_DATA_HOME or ~/.local/share).
pub fn dir_in(runtime: Option<&str>, data: &Path) -> PathBuf {
    if let Some(r) = runtime {
        let p = Path::new(r);
        if p.is_absolute() {
            return p.join("vaanam-view");
        }
    }
    data.join("vaanam").join("view")
}

/// $VAANAM_VIEW_DIR when it is an absolute path (for tests), else `dir_in` with the environment of this process.
pub fn dir() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_VIEW_DIR") {
        let p = PathBuf::from(&v);
        if p.is_absolute() {
            return p;
        }
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok();
    let data = match std::env::var("XDG_DATA_HOME") {
        Ok(v) if !v.is_empty() && Path::new(&v).is_absolute() => PathBuf::from(v),
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            PathBuf::from(home).join(".local").join("share")
        }
    };
    dir_in(runtime.as_deref(), &data)
}

/// "view-<pid>-<number>.txt"
pub fn name(pid: u32, number: u32) -> String {
    format!("view-{}-{}.txt", pid, number)
}

/// The pid of such a name; None for every other name (digits only, nothing before or after).
pub fn pid_of(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("view-")?;
    let rest = rest.strip_suffix(".txt")?;
    let mut parts = rest.split('-');
    let pid_part = parts.next()?;
    let num_part = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if pid_part.is_empty() || num_part.is_empty() {
        return None;
    }
    if !pid_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !num_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    pid_part.parse::<u32>().ok()
}

/// The files that nobody needs: names of ours whose window (pid) is `own` or is not alive.
/// Other names are never in the answer.
pub fn stale(names: &[String], own: u32, alive: &dyn Fn(u32) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for n in names {
        if let Some(pid) = pid_of(n) {
            if pid == own || !alive(pid) {
                out.push(n.clone());
            }
        }
    }
    out
}

fn alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let r = unsafe { libc::kill(pid as i32, 0) };
    if r == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// At the start of a window: delete the stale files of `dir`. No error when the folder is not there.
/// A link is not followed.
pub fn clear_stale(dir: &Path) {
    let own = std::process::id();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        if let Ok(name) = entry.file_name().into_string() {
            names.push(name);
        }
    }
    for name in stale(&names, own, &alive) {
        let path = dir.join(&name);
        if let Err(e) = std::fs::remove_file(&path) {
            eprintln!("pagerfile: cannot remove {}: {}", path.display(), e);
        }
    }
}

/// At the end of a window: delete the files of this process in `dir`.
pub fn clear_own(dir: &Path) {
    let own = std::process::id();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };
        if pid_of(&name) == Some(own) {
            let path = dir.join(&name);
            if let Err(e) = std::fs::remove_file(&path) {
                eprintln!("pagerfile: cannot remove {}: {}", path.display(), e);
            }
        }
    }
}

/// The words of a command as the user writes it in config.json or $PAGER: blanks separate,
/// '..' and ".." group, a backslash outside of '..' takes the next character as it is.
/// None for an open quote or no word. No variables, no wildcards, no `;` or `|` meaning:
/// these are normal characters.
pub fn words(text: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q != '\'' {
                match chars.next() {
                    Some(nc) => cur.push(nc),
                    None => cur.push('\\'),
                }
            } else {
                cur.push(c);
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            in_word = true;
        } else if c == '\\' {
            match chars.next() {
                Some(nc) => cur.push(nc),
                None => cur.push('\\'),
            }
            in_word = true;
        } else if c.is_whitespace() {
            if in_word {
                out.push(std::mem::take(&mut cur));
                in_word = false;
            }
        } else {
            cur.push(c);
            in_word = true;
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_word {
        out.push(cur);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// The program and its arguments, the file last. First choice `setting`, then `pager` ($PAGER),
/// then "less"; a choice counts only when `words` accepts it, it is not empty and `has(program)`
/// is true. When nothing is there (also no less): None.
/// `at_end`: the last lines are wanted first: for less add "+G", for vi, vim, nvim and view add "+",
/// directly before the file; other programs get nothing. Look at the file name of the program
/// (`/usr/bin/less` is less). Not when an argument of the user starts with '+' already.
pub fn command(
    setting: &str,
    pager: Option<&str>,
    at_end: bool,
    file: &Path,
    has: &dyn Fn(&str) -> bool,
) -> Option<Vec<String>> {
    let candidates: [Option<&str>; 3] = [Some(setting), pager, Some("less")];
    for cand in candidates.iter().flatten() {
        let w = match words(cand) {
            Some(w) if !w.is_empty() => w,
            _ => continue,
        };
        let prog = match w.first() {
            Some(p) => p,
            None => continue,
        };
        if !has(prog) {
            continue;
        }
        let mut args: Vec<String> = w.clone();
        let user_has_plus = args.iter().skip(1).any(|a| a.starts_with('+'));
        if at_end && !user_has_plus {
            let base = Path::new(prog)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(prog.as_str());
            match base {
                "less" => args.push("+G".to_string()),
                "vi" | "vim" | "nvim" | "view" => args.push("+".to_string()),
                _ => {}
            }
        }
        args.push(file.to_string_lossy().into_owned());
        return Some(args);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_cases() {
        assert_eq!(words("nvim -R"), Some(vec!["nvim".to_string(), "-R".to_string()]));
        assert_eq!(
            words("less -R '+/a b'"),
            Some(vec!["less".to_string(), "-R".to_string(), "+/a b".to_string()])
        );
        assert_eq!(
            words("\"/opt/my pager/x\" a\\ b"),
            Some(vec!["/opt/my pager/x".to_string(), "a b".to_string()])
        );
        assert_eq!(words("'open"), None);
        assert_eq!(words("  "), None);
        assert_eq!(
            words("sh -c \"a; b\""),
            Some(vec!["sh".to_string(), "-c".to_string(), "a; b".to_string()])
        );
    }

    #[test]
    fn command_cases() {
        let file = Path::new("/tmp/x.txt");
        let has_all = |_p: &str| true;
        let has_none = |_p: &str| false;
        let has_less = |p: &str| p == "less";
        let has_nvim = |p: &str| p == "nvim";
        let has_most = |p: &str| p == "most";

        // setting wins
        let r = command("myprog -x", Some("less"), false, file, &has_all);
        assert_eq!(
            r,
            Some(vec!["myprog".to_string(), "-x".to_string(), "/tmp/x.txt".to_string()])
        );

        // missing program falls to $PAGER, then less
        let r = command("missing", Some("less"), false, file, &has_less);
        assert_eq!(r, Some(vec!["less".to_string(), "/tmp/x.txt".to_string()]));
        let r = command("missing", None, false, file, &has_less);
        assert_eq!(r, Some(vec!["less".to_string(), "/tmp/x.txt".to_string()]));

        // +G for less at_end, not when user has +F
        let r = command("less", None, true, file, &has_less);
        assert_eq!(
            r,
            Some(vec!["less".to_string(), "+G".to_string(), "/tmp/x.txt".to_string()])
        );
        let r = command("less +F", None, true, file, &has_less);
        assert_eq!(
            r,
            Some(vec!["less".to_string(), "+F".to_string(), "/tmp/x.txt".to_string()])
        );

        // + for nvim
        let r = command("nvim", None, true, file, &has_nvim);
        assert_eq!(
            r,
            Some(vec!["nvim".to_string(), "+".to_string(), "/tmp/x.txt".to_string()])
        );

        // most gets nothing
        let r = command("most", None, true, file, &has_most);
        assert_eq!(r, Some(vec!["most".to_string(), "/tmp/x.txt".to_string()]));

        // none -> None
        let r = command("missing", None, false, file, &has_none);
        assert_eq!(r, None);
    }

    #[test]
    fn pid_of_cases() {
        assert_eq!(pid_of("view-12-3.txt"), Some(12));
        assert_eq!(pid_of("view-12.txt"), None);
        assert_eq!(pid_of("view--1.txt"), None);
        assert_eq!(pid_of("xview-1-2.txt"), None);
        assert_eq!(pid_of("view-1-2.txt.bak"), None);
    }

    #[test]
    fn stale_cases() {
        let names = vec![
            "view-1-1.txt".to_string(),
            "view-2-1.txt".to_string(),
            "view-3-1.txt".to_string(),
            "notes.txt".to_string(),
        ];
        let alive = |pid: u32| pid == 1;
        let r = stale(&names, 2, &alive);
        assert_eq!(r, vec!["view-2-1.txt".to_string(), "view-3-1.txt".to_string()]);
    }

    #[test]
    fn clear_stale_cases() {
        let dir = std::env::temp_dir().join(format!("vaanam-pagerfile-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("notes.txt");
        let live = dir.join(name(1, 1));
        let dead = dir.join(name(999999999, 1));
        std::fs::write(&notes, b"keep").unwrap();
        std::fs::write(&live, b"live").unwrap();
        std::fs::write(&dead, b"dead").unwrap();

        clear_stale(&dir);

        assert!(notes.exists());
        assert!(live.exists());
        assert!(!dead.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
