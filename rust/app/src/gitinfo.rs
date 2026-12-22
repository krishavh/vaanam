//! Git repository facts for the side panel: parser and background reader.
#![allow(dead_code)] // The window wires this module in the next step.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Info {
    pub root: String,
    pub name: String,
    pub branch: String,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub staged: u32,
    pub changed: u32,
    pub untracked: u32,
    pub conflicts: u32,
    pub stash: u32,
    pub state: Option<&'static str>,
    pub last_subject: String,
    pub last_time: i64,
}

/// Parser of `git status --porcelain=v2 --branch --show-stash -z --untracked-files=normal`.
/// Unknown lines are skipped. Never panics.
pub fn parse_status(out: &[u8]) -> Info {
    let mut info = Info::default();
    let mut oid: Option<String> = None;
    let mut head: Option<String> = None;
    let tokens: Vec<&[u8]> = out.split(|&b| b == 0).collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i];
        i += 1;
        if tok.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(tok);
        if let Some(rest) = s.strip_prefix("# ") {
            if let Some(v) = rest.strip_prefix("branch.oid ") {
                oid = Some(v.trim().to_string());
            } else if let Some(v) = rest.strip_prefix("branch.head ") {
                head = Some(v.trim().to_string());
            } else if let Some(v) = rest.strip_prefix("branch.upstream ") {
                info.upstream = Some(v.trim().to_string());
            } else if let Some(v) = rest.strip_prefix("branch.ab ") {
                let mut parts = v.split_whitespace();
                if let Some(a) = parts.next() {
                    if let Some(n) = a.strip_prefix('+') {
                        info.ahead = n.parse().unwrap_or(0);
                    }
                }
                if let Some(b) = parts.next() {
                    if let Some(n) = b.strip_prefix('-') {
                        info.behind = n.parse().unwrap_or(0);
                    }
                }
            } else if let Some(v) = rest.strip_prefix("stash ") {
                info.stash = v.trim().parse().unwrap_or(0);
            }
            continue;
        }
        if s.starts_with("1 ") {
            let mut fields = s.splitn(3, ' ');
            let _ = fields.next();
            if let Some(xy) = fields.next() {
                let mut chars = xy.chars();
                let x = chars.next().unwrap_or('.');
                let y = chars.next().unwrap_or('.');
                if x != '.' {
                    info.staged += 1;
                }
                if y != '.' {
                    info.changed += 1;
                }
            }
            continue;
        }
        if s.starts_with("2 ") {
            let mut fields = s.splitn(3, ' ');
            let _ = fields.next();
            if let Some(xy) = fields.next() {
                let mut chars = xy.chars();
                let x = chars.next().unwrap_or('.');
                let y = chars.next().unwrap_or('.');
                if x != '.' {
                    info.staged += 1;
                }
                if y != '.' {
                    info.changed += 1;
                }
            }
            // Rename/copy records carry the original path as the next NUL field.
            if i < tokens.len() {
                i += 1;
            }
            continue;
        }
        if s.starts_with("u ") {
            info.conflicts += 1;
            continue;
        }
        if s.starts_with("? ") {
            info.untracked += 1;
            continue;
        }
        if s.starts_with("! ") {
            continue;
        }
    }
    if let Some(h) = head {
        if h == "(detached)" {
            info.detached = true;
        } else {
            info.branch = h;
            info.detached = false;
        }
    }
    if info.detached {
        if let Some(o) = oid {
            if o != "(initial)" && !o.is_empty() {
                info.branch = o.chars().take(7).collect();
            }
        }
    }
    info
}

/// The folder that holds `.git` (folder or file) for `cwd` or a parent; None outside of a repository.
/// File reads only.
pub fn find_root(cwd: &str) -> Option<String> {
    let mut cur = PathBuf::from(cwd);
    loop {
        if cur.join(".git").exists() {
            return Some(cur.to_string_lossy().into_owned());
        }
        match cur.parent() {
            Some(p) if p != cur => cur = p.to_path_buf(),
            _ => return None,
        }
    }
}

/// The real git folder of a root (follows a `.git` file with `gitdir:`).
pub fn git_dir(root: &str) -> Option<String> {
    let dot = Path::new(root).join(".git");
    if dot.is_dir() {
        return Some(dot.to_string_lossy().into_owned());
    }
    if dot.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("gitdir:") {
                let p = rest.trim();
                if p.is_empty() {
                    return None;
                }
                let path = Path::new(p);
                let full = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    Path::new(root).join(path)
                };
                return Some(normalize_path(&full).to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// Lexical path cleanup: drops `.` and resolves `..` without touching the filesystem.
fn normalize_path(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// State from the files MERGE_HEAD, rebase-merge, rebase-apply, CHERRY_PICK_HEAD,
/// REVERT_HEAD, BISECT_LOG.
pub fn state_of(git_dir: &str) -> Option<&'static str> {
    let g = Path::new(git_dir);
    if g.join("rebase-merge").is_dir() || g.join("rebase-apply").is_dir() {
        return Some("rebasing");
    }
    if g.join("MERGE_HEAD").is_file() {
        return Some("merging");
    }
    if g.join("CHERRY_PICK_HEAD").is_file() {
        return Some("cherry-picking");
    }
    if g.join("REVERT_HEAD").is_file() {
        return Some("reverting");
    }
    if g.join("BISECT_LOG").is_file() {
        return Some("bisecting");
    }
    None
}

/// One short line for people: "3 changed · 1 new · 2 staged", "clean", "2 conflicts".
pub fn words(i: &Info) -> String {
    let mut parts: Vec<String> = Vec::new();
    if i.conflicts > 0 {
        parts.push(format!(
            "{} conflict{}",
            i.conflicts,
            if i.conflicts == 1 { "" } else { "s" }
        ));
    }
    if i.changed > 0 {
        parts.push(format!("{} changed", i.changed));
    }
    if i.untracked > 0 {
        parts.push(format!("{} new", i.untracked));
    }
    if i.staged > 0 {
        parts.push(format!("{} staged", i.staged));
    }
    if parts.is_empty() {
        "clean".to_string()
    } else {
        parts.join(" · ")
    }
}

/// "2 to push", "1 to pull", "2 to push · 1 to pull", "" when even or without an upstream.
pub fn sync_words(i: &Info) -> String {
    if i.upstream.is_none() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    if i.ahead > 0 {
        parts.push(format!("{} to push", i.ahead));
    }
    if i.behind > 0 {
        parts.push(format!("{} to pull", i.behind));
    }
    parts.join(" · ")
}

struct Job {
    cwd: String,
    gen: u64,
}

type ResultMsg = (u64, String, Option<Info>);

/// Background reader: one worker thread, one question at a time, newest wins.
pub struct Reader {
    pending: Arc<Mutex<Option<Job>>>,
    wake_tx: Sender<()>,
    result_rx: Mutex<Receiver<ResultMsg>>,
    last: Mutex<Option<(String, Instant)>>,
    gen: AtomicU64,
}

impl Reader {
    pub fn new() -> Self {
        let pending = Arc::new(Mutex::new(None));
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let (result_tx, result_rx) = mpsc::channel::<ResultMsg>();
        let p = Arc::clone(&pending);
        let _ = thread::Builder::new()
            .name("vaanam-gitinfo".to_string())
            .spawn(move || worker(p, wake_rx, result_tx));
        Reader {
            pending,
            wake_tx,
            result_rx: Mutex::new(result_rx),
            last: Mutex::new(None),
            gen: AtomicU64::new(1),
        }
    }

    /// Ask for a folder. Returns at once. The same folder asked again within 1500 ms
    /// is not read again unless `force`.
    pub fn ask(&self, cwd: &str, force: bool) {
        {
            let mut last = match self.last.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            if !force {
                if let Some((ref c, t)) = *last {
                    if c == cwd && t.elapsed() < Duration::from_millis(1500) {
                        return;
                    }
                }
            }
            *last = Some((cwd.to_string(), Instant::now()));
        }
        let gen = self.gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut slot) = self.pending.lock() {
            *slot = Some(Job {
                cwd: cwd.to_string(),
                gen,
            });
        }
        let _ = self.wake_tx.send(());
    }

    /// The newest answer since the last call: Some((cwd, Some(info))) or
    /// Some((cwd, None)) = no repository.
    pub fn poll(&self) -> Option<(String, Option<Info>)> {
        let rx = match self.result_rx.lock() {
            Ok(g) => g,
            Err(_) => return None,
        };
        let mut newest: Option<ResultMsg> = None;
        loop {
            match rx.try_recv() {
                Ok(msg) => newest = Some(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        newest.map(|(_, cwd, info)| (cwd, info))
    }
}

fn worker(
    pending: Arc<Mutex<Option<Job>>>,
    wake_rx: Receiver<()>,
    result_tx: Sender<ResultMsg>,
) {
    let mut slow: HashMap<String, Instant> = HashMap::new();
    loop {
        match wake_rx.recv() {
            Ok(()) => {}
            Err(_) => break,
        }
        let job = match pending.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => None,
        };
        let job = match job {
            Some(j) => j,
            None => continue,
        };
        let info = process(&job.cwd, &mut slow);
        let _ = result_tx.send((job.gen, job.cwd, info));
    }
}

fn process(cwd: &str, slow: &mut HashMap<String, Instant>) -> Option<Info> {
    let root = find_root(cwd)?;
    let name = Path::new(&root)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let gdir = git_dir(&root)?;
    let state = state_of(&gdir);

    if let Some(t) = slow.get(&root) {
        if t.elapsed() < Duration::from_secs(60) {
            return Some(fallback_info(&root, &name, &gdir, state));
        }
    }

    // core.fsmonitor=false: a repository made by a stranger must not start a program
    // just because the window looks at it. core.hooksPath=/dev/null blocks hooks too.
    let status_args = [
        "-C",
        &root,
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=/dev/null",
        "--no-optional-locks",
        "status",
        "--porcelain=v2",
        "--branch",
        "--show-stash",
        "-z",
        "--untracked-files=normal",
    ];
    let status = match run_git(&status_args, Duration::from_millis(1500), 1_048_576) {
        GitOut::Ok(bytes) => bytes,
        GitOut::Timeout => {
            slow.insert(root.clone(), Instant::now());
            return Some(fallback_info(&root, &name, &gdir, state));
        }
        GitOut::Failed => {
            return Some(fallback_info(&root, &name, &gdir, state));
        }
    };

    let mut info = parse_status(&status);
    info.root = root.clone();
    info.name = name.clone();
    info.state = state;

    let log_args = [
        "-C",
        &root,
        "--no-optional-locks",
        "log",
        "-1",
        "--format=%ct%x00%s",
    ];
    match run_git(&log_args, Duration::from_millis(1500), 1_048_576) {
        GitOut::Ok(bytes) => {
            if let Some((ts, subject)) = parse_log(&bytes) {
                info.last_time = ts;
                info.last_subject = subject;
            }
        }
        GitOut::Timeout => {
            slow.insert(root.clone(), Instant::now());
            return Some(fallback_info(&root, &name, &gdir, state));
        }
        GitOut::Failed => {}
    }
    Some(info)
}

fn fallback_info(
    root: &str,
    name: &str,
    gdir: &str,
    state: Option<&'static str>,
) -> Info {
    let mut info = Info {
        root: root.to_string(),
        name: name.to_string(),
        state,
        ..Info::default()
    };
    if let Ok(text) = std::fs::read_to_string(Path::new(gdir).join("HEAD")) {
        let line = text.trim();
        if let Some(rest) = line.strip_prefix("ref: refs/heads/") {
            info.branch = rest.to_string();
            info.detached = false;
        } else if let Some(rest) = line.strip_prefix("ref: ") {
            info.branch = rest.rsplit('/').next().unwrap_or(rest).to_string();
            info.detached = false;
        } else if !line.is_empty() {
            info.branch = line.chars().take(7).collect();
            info.detached = true;
        }
    }
    info
}

fn parse_log(bytes: &[u8]) -> Option<(i64, String)> {
    let text = String::from_utf8_lossy(bytes);
    let mut parts = text.splitn(2, '\0');
    let ts = parts.next()?.trim().parse::<i64>().ok()?;
    let subject = parts.next().unwrap_or("").trim_end_matches('\n').to_string();
    Some((ts, subject))
}

enum GitOut {
    Ok(Vec<u8>),
    Timeout,
    Failed,
}

fn run_git(args: &[&str], timeout: Duration, limit: usize) -> GitOut {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return GitOut::Failed,
    };
    let stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut buf: Vec<u8> = Vec::new();
        if let Some(mut out) = stdout {
            let mut chunk = [0u8; 8192];
            loop {
                match out.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if buf.len() < limit {
                            let take = (limit - buf.len()).min(n);
                            buf.extend_from_slice(&chunk[..take]);
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let bytes = reader.join().unwrap_or_default();
    if timed_out {
        GitOut::Timeout
    } else {
        GitOut::Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = TEMP_SEQ.fetch_add(1, Ordering::SeqCst);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "vaanam-gitinfo-{}-{}-{}-{}",
                tag,
                std::process::id(),
                n,
                nanos
            ));
            let _ = std::fs::create_dir_all(&path);
            TempDir { path }
        }
        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn status_bytes(lines: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        for l in lines {
            out.extend_from_slice(l.as_bytes());
            out.push(0);
        }
        out
    }

    #[test]
    fn parse_ordinary_changed_and_staged() {
        let out = status_bytes(&[
            "# branch.oid 1111111111111111111111111111111111111111",
            "# branch.head main",
            "1 M. N... 100644 100644 100644 aaa bbb file.txt",
            "1 .M N... 100644 100644 100644 aaa bbb other.txt",
            "1 MM N... 100644 100644 100644 aaa bbb both.txt",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.branch, "main");
        assert_eq!(i.staged, 2);
        assert_eq!(i.changed, 2);
    }

    #[test]
    fn parse_untracked() {
        let out = status_bytes(&["# branch.head main", "? new.txt", "? dir/new2.txt"]);
        let i = parse_status(&out);
        assert_eq!(i.untracked, 2);
    }

    #[test]
    fn parse_conflicts() {
        let out = status_bytes(&[
            "# branch.head main",
            "u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.txt",
            "u AA N... 100644 100644 100644 100644 aaa bbb ccc both.txt",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.conflicts, 2);
        assert_eq!(i.staged, 0);
        assert_eq!(i.changed, 0);
    }

    #[test]
    fn parse_rename_skips_original_path() {
        let out = status_bytes(&[
            "# branch.head main",
            "2 R. N... 100644 100644 100644 aaa bbb R100 new name.txt",
            "old name.txt",
            "? after.txt",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.staged, 1);
        assert_eq!(i.untracked, 1);
    }

    #[test]
    fn parse_detached_head() {
        let out = status_bytes(&[
            "# branch.oid 3f2a91c123456789012345678901234567890123",
            "# branch.head (detached)",
        ]);
        let i = parse_status(&out);
        assert!(i.detached);
        assert_eq!(i.branch, "3f2a91c");
    }

    #[test]
    fn parse_no_upstream() {
        let out = status_bytes(&["# branch.head main", "# branch.oid 1111111"]);
        let i = parse_status(&out);
        assert_eq!(i.upstream, None);
        assert_eq!(i.ahead, 0);
        assert_eq!(i.behind, 0);
    }

    #[test]
    fn parse_initial_commit() {
        let out = status_bytes(&[
            "# branch.oid (initial)",
            "# branch.head main",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.branch, "main");
        assert!(!i.detached);
    }

    #[test]
    fn parse_names_with_spaces_and_line_breaks() {
        let out = status_bytes(&[
            "# branch.head main",
            "1 .M N... 100644 100644 100644 aaa bbb a file with spaces.txt",
            "? line\nbreak.txt",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.changed, 1);
        assert_eq!(i.untracked, 1);
    }

    #[test]
    fn parse_stash() {
        let out = status_bytes(&["# branch.head main", "# stash 3"]);
        let i = parse_status(&out);
        assert_eq!(i.stash, 3);
    }

    #[test]
    fn parse_ahead_behind() {
        let out = status_bytes(&[
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
        ]);
        let i = parse_status(&out);
        assert_eq!(i.upstream.as_deref(), Some("origin/main"));
        assert_eq!(i.ahead, 2);
        assert_eq!(i.behind, 1);
    }

    #[test]
    fn parse_unknown_lines_skipped() {
        let out = status_bytes(&["# branch.head main", "X weird line", "1 .M N... a b c d e f"]);
        let i = parse_status(&out);
        assert_eq!(i.branch, "main");
        assert_eq!(i.changed, 1);
    }

    #[test]
    fn words_clean() {
        let i = Info::default();
        assert_eq!(words(&i), "clean");
    }

    #[test]
    fn words_changed_new_staged() {
        let i = Info {
            changed: 3,
            untracked: 1,
            staged: 2,
            ..Info::default()
        };
        assert_eq!(words(&i), "3 changed · 1 new · 2 staged");
    }

    #[test]
    fn words_conflicts() {
        let i = Info {
            conflicts: 2,
            ..Info::default()
        };
        assert_eq!(words(&i), "2 conflicts");
    }

    #[test]
    fn sync_words_none() {
        let i = Info::default();
        assert_eq!(sync_words(&i), "");
    }

    #[test]
    fn sync_words_ahead() {
        let i = Info {
            upstream: Some("origin/main".to_string()),
            ahead: 2,
            ..Info::default()
        };
        assert_eq!(sync_words(&i), "2 to push");
    }

    #[test]
    fn sync_words_behind() {
        let i = Info {
            upstream: Some("origin/main".to_string()),
            behind: 1,
            ..Info::default()
        };
        assert_eq!(sync_words(&i), "1 to pull");
    }

    #[test]
    fn sync_words_both() {
        let i = Info {
            upstream: Some("origin/main".to_string()),
            ahead: 2,
            behind: 1,
            ..Info::default()
        };
        assert_eq!(sync_words(&i), "2 to push · 1 to pull");
    }

    #[test]
    fn find_root_with_git_dir() {
        let t = TempDir::new("rootdir");
        let repo = t.path().join("repo");
        let sub = repo.join("a").join("b");
        let _ = std::fs::create_dir_all(&sub);
        let _ = std::fs::create_dir_all(repo.join(".git"));
        let found = find_root(&sub.to_string_lossy()).unwrap();
        assert_eq!(Path::new(&found), repo.as_path());
    }

    #[test]
    fn find_root_with_git_file() {
        let t = TempDir::new("rootfile");
        let repo = t.path().join("repo");
        let sub = repo.join("sub");
        let _ = std::fs::create_dir_all(&sub);
        let _ = std::fs::write(repo.join(".git"), "gitdir: /tmp/elsewhere\n");
        let found = find_root(&sub.to_string_lossy()).unwrap();
        assert_eq!(Path::new(&found), repo.as_path());
    }

    #[test]
    fn find_root_outside_repo() {
        let t = TempDir::new("noroot");
        let dir = t.path().join("plain");
        let _ = std::fs::create_dir_all(&dir);
        assert_eq!(find_root(&dir.to_string_lossy()), None);
    }

    #[test]
    fn git_dir_follows_gitdir_file() {
        let t = TempDir::new("gitdir");
        let repo = t.path().join("repo");
        let real = t.path().join("realgit");
        let _ = std::fs::create_dir_all(&repo);
        let _ = std::fs::create_dir_all(&real);
        let _ = std::fs::write(repo.join(".git"), "gitdir: ../realgit\n");
        let g = git_dir(&repo.to_string_lossy()).unwrap();
        assert_eq!(Path::new(&g), real.as_path());
    }

    #[test]
    fn state_of_merging() {
        let t = TempDir::new("merge");
        let g = t.path().join("git");
        let _ = std::fs::create_dir_all(&g);
        let _ = std::fs::write(g.join("MERGE_HEAD"), "abc\n");
        assert_eq!(state_of(&g.to_string_lossy()), Some("merging"));
    }

    #[test]
    fn state_of_rebasing() {
        let t = TempDir::new("rebase");
        let g = t.path().join("git");
        let _ = std::fs::create_dir_all(g.join("rebase-merge"));
        assert_eq!(state_of(&g.to_string_lossy()), Some("rebasing"));
    }

    #[test]
    fn state_of_cherry_pick() {
        let t = TempDir::new("cherry");
        let g = t.path().join("git");
        let _ = std::fs::create_dir_all(&g);
        let _ = std::fs::write(g.join("CHERRY_PICK_HEAD"), "abc\n");
        assert_eq!(state_of(&g.to_string_lossy()), Some("cherry-picking"));
    }

    #[test]
    fn state_of_revert() {
        let t = TempDir::new("revert");
        let g = t.path().join("git");
        let _ = std::fs::create_dir_all(&g);
        let _ = std::fs::write(g.join("REVERT_HEAD"), "abc\n");
        assert_eq!(state_of(&g.to_string_lossy()), Some("reverting"));
    }

    #[test]
    fn state_of_bisect() {
        let t = TempDir::new("bisect");
        let g = t.path().join("git");
        let _ = std::fs::create_dir_all(&g);
        let _ = std::fs::write(g.join("BISECT_LOG"), "abc\n");
        assert_eq!(state_of(&g.to_string_lossy()), Some("bisecting"));
    }

    #[test]
    fn real_git_repository() {
        let ok = Command::new("git")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let t = TempDir::new("real");
        let repo = t.path().join("repo");
        let _ = std::fs::create_dir_all(&repo);
        let run = |args: &[&str]| {
            let _ = Command::new("git")
                .args(args)
                .current_dir(&repo)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        };
        run(&["init"]);
        let _ = std::fs::write(repo.join("file.txt"), "hello\n");
        run(&["add", "file.txt"]);
        run(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-m",
            "first commit",
        ]);
        let mut slow = HashMap::new();
        let info = process(&repo.to_string_lossy(), &mut slow).unwrap();
        assert_eq!(Path::new(&info.root), repo.as_path());
        assert_eq!(info.name, "repo");
        assert!(!info.branch.is_empty());
        assert_eq!(info.last_subject, "first commit");
        assert!(info.last_time > 0);
        assert_eq!(info.staged, 0);
        assert_eq!(info.changed, 0);
    }

    #[test]
    fn reader_returns_answer() {
        let ok = Command::new("git")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return;
        }
        let t = TempDir::new("reader");
        let repo = t.path().join("repo");
        let _ = std::fs::create_dir_all(&repo);
        let _ = Command::new("git")
            .args(["init"])
            .current_dir(&repo)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let r = Reader::new();
        r.ask(&repo.to_string_lossy(), true);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut got = None;
        while Instant::now() < deadline {
            if let Some(ans) = r.poll() {
                got = Some(ans);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let (cwd, info) = got.expect("reader answer");
        assert_eq!(cwd, repo.to_string_lossy());
        assert!(info.is_some());
    }
}
