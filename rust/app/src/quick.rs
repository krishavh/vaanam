//! Pure rules, the lock and the call of the quick window (`vaanam --quick`):
//! one window for each user; the first call opens it, the next ones only show
//! and hide it. No GTK here.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

// A process loses its record lock when it closes ANY descriptor of the same
// file, so a file whose lock is ours is never opened again.
static MINE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static KEEP: Mutex<Vec<Lock>> = Mutex::new(Vec::new());
static QUICK: AtomicBool = AtomicBool::new(false);

/// Folder of the quick window's lock files, beside the anchor's run folder.
pub fn dir() -> PathBuf {
    beside(&crate::anchor::run_dir())
}

fn beside(run: &Path) -> PathBuf {
    match (run.parent(), run.file_name()) {
        (Some(parent), Some(name)) => {
            let mut s = name.to_os_string();
            s.push("-quick");
            parent.join(s)
        }
        _ => run.join("quick"),
    }
}

/// A held lock; the open file keeps the record lock alive.
pub struct Lock {
    #[allow(dead_code)]
    file: File,
}

/// Result of trying to take a lock file.
pub enum Take {
    Got(Lock),
    Held(i32),
    Broken(String),
}

fn lock_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

// A record lock and not flock: the window forks the anchor, which lives on when
// the window is killed. An flock would live on in that child; a record lock
// ends with the process that took it.
fn set_lock(fd: i32, fl: &libc::flock) -> io::Result<()> {
    // SAFETY: fd is a valid descriptor and fl points to a live flock struct.
    let r = unsafe { libc::fcntl(fd, libc::F_SETLK, fl as *const libc::flock) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn get_lock(fd: i32, fl: &mut libc::flock) -> io::Result<()> {
    // SAFETY: fd is a valid descriptor and fl points to a live flock struct.
    let r = unsafe { libc::fcntl(fd, libc::F_GETLK, fl as *mut libc::flock) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn make_flock() -> libc::flock {
    // SAFETY: a flock is plain old data; zero is a valid value.
    let mut fl: libc::flock = unsafe { std::mem::zeroed() };
    fl.l_type = libc::F_WRLCK as _;
    fl.l_whence = libc::SEEK_SET as _;
    fl.l_start = 0;
    fl.l_len = 0;
    fl
}

fn is_free(fl: &libc::flock) -> bool {
    fl.l_type as i32 == libc::F_UNLCK as i32
}

/// Take the named lock in `dir`; creates the folder with mode 0700 if needed.
pub fn take(dir: &Path, name: &str) -> Take {
    if let Err(e) = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
    {
        return Take::Broken(format!("{}: {}", dir.display(), e));
    }

    let meta = match fs::metadata(dir) {
        Ok(m) => m,
        Err(e) => return Take::Broken(format!("{}: {}", dir.display(), e)),
    };
    // SAFETY: getuid takes no arguments and cannot fail.
    if meta.uid() != unsafe { libc::getuid() } {
        return Take::Broken(format!("{}: not owned by this user", dir.display()));
    }
    if meta.mode() & 0o077 != 0 {
        if let Err(e) = fs::set_permissions(dir, fs::Permissions::from_mode(0o700)) {
            return Take::Broken(format!("{}: {}", dir.display(), e));
        }
    }

    let path = dir.join(name);
    {
        let mine = MINE.lock().unwrap_or_else(|p| p.into_inner());
        if mine.iter().any(|p| p == &path) {
            return Take::Held(std::process::id() as i32);
        }
    }

    let file = match lock_file(&path) {
        Ok(f) => f,
        Err(e) => return Take::Broken(format!("{}: {}", path.display(), e)),
    };

    let fd = file.as_raw_fd();
    let fl = make_flock();
    let mut rounds = 0u8;
    loop {
        match set_lock(fd, &fl) {
            Ok(()) => {
                MINE.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(path);
                return Take::Got(Lock { file });
            }
            Err(e) => {
                let mut q = make_flock();
                match get_lock(fd, &mut q) {
                    Ok(()) => {
                        if is_free(&q) {
                            rounds += 1;
                            if rounds >= 3 {
                                return Take::Broken(format!("{}: {}", path.display(), e));
                            }
                            continue;
                        }
                        if q.l_pid > 0 {
                            return Take::Held(q.l_pid as i32);
                        }
                        return Take::Broken(format!("{}: {}", path.display(), e));
                    }
                    Err(e2) => {
                        return Take::Broken(format!("{}: {} / {}", path.display(), e, e2));
                    }
                }
            }
        }
    }
}

fn who(dir: &Path, name: &str) -> Option<i32> {
    let path = dir.join(name);
    {
        let mine = MINE.lock().unwrap_or_else(|p| p.into_inner());
        if mine.iter().any(|p| p == &path) {
            return Some(std::process::id() as i32);
        }
    }

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .ok()?;
    let fd = file.as_raw_fd();
    let mut q = make_flock();
    get_lock(fd, &mut q).ok()?;
    if is_free(&q) {
        return None;
    }
    if q.l_pid > 0 {
        Some(q.l_pid as i32)
    } else {
        None
    }
}

/// What the caller of the quick window should do.
pub enum Call {
    Open,
    Done(i32),
}

/// Ask the running quick window to show or hide; open one if none is running.
pub fn call() -> Call {
    let d = dir();
    let mut show_only = false;
    let start = Instant::now();
    loop {
        match take(&d, "window.lock") {
            Take::Got(lock) => {
                KEEP.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(lock);
                QUICK.store(true, Ordering::SeqCst);
                return Call::Open;
            }
            Take::Held(pid) => {
                if crate::handoff::ask_quick(pid, show_only) {
                    return Call::Done(0);
                }
                show_only = true;
            }
            Take::Broken(text) => {
                eprintln!("vaanam: quick window: {text}");
                return Call::Done(1);
            }
        }
        if start.elapsed() >= Duration::from_secs(10) {
            eprintln!("vaanam: the quick window does not answer");
            return Call::Done(1);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// True when this process is the quick window.
pub fn is_quick() -> bool {
    QUICK.load(Ordering::SeqCst)
}

/// Pid of the process that holds the quick window lock, if any.
pub fn holder() -> Option<i32> {
    if is_quick() {
        Some(std::process::id() as i32)
    } else {
        who(&dir(), "window.lock")
    }
}

/// Take the key lock of the quick window; true when this process holds it.
pub fn take_key() -> bool {
    match take(&dir(), "key.lock") {
        Take::Got(lock) => {
            KEEP.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(lock);
            true
        }
        Take::Held(pid) => pid == std::process::id() as i32,
        Take::Broken(text) => {
            eprintln!("vaanam: quick key: {text}");
            false
        }
    }
}

/// State machine of the show/hide toggle, with the time as a parameter.
#[derive(Default)]
pub struct Switch {
    last: Option<u64>,
    blurred: Option<u64>,
}

/// What the toggle should do now.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Act {
    Show,
    Hide,
    Nothing,
}

impl Switch {
    /// Decide what to do at time `now` (milliseconds).
    pub fn ask(&mut self, now: u64, show_only: bool, visible: bool) -> Act {
        if show_only {
            if visible {
                return Act::Nothing;
            }
            self.last = Some(now);
            self.blurred = None;
            return Act::Show;
        }

        if let Some(last) = self.last {
            if now.saturating_sub(last) < 120 {
                return Act::Nothing;
            }
        }

        if visible {
            self.last = Some(now);
            self.blurred = None;
            return Act::Hide;
        }

        if let Some(b) = self.blurred {
            if now.saturating_sub(b) < 300 {
                self.blurred = None;
                return Act::Nothing;
            }
        }

        self.last = Some(now);
        self.blurred = None;
        Act::Show
    }

    /// Record that the window lost focus at time `now`.
    pub fn hidden_by_blur(&mut self, now: u64) {
        self.blurred = Some(now);
    }
}

/// Size of the quick window for `kind` on the smallest monitor.
pub fn size(kind: &str, monitors: &[(i32, i32)], normal: (i32, i32)) -> (i32, i32, bool) {
    let mut smallest: Option<(i32, i32)> = None;
    for &(w, h) in monitors {
        if w <= 0 || h <= 0 {
            continue;
        }
        match smallest {
            Some((sw, _)) if sw <= w => {}
            _ => smallest = Some((w, h)),
        }
    }

    let (mw, mh) = match smallest {
        Some(m) => m,
        None => return (normal.0, normal.1, false),
    };

    match kind {
        "max" => (normal.0, normal.1, true),
        "normal" => (normal.0, normal.1, false),
        _ => {
            let mut hh = (mh as i64 * 55 / 100) as i32;
            if hh < 320 {
                hh = 320;
            }
            if hh > mh {
                hh = mh;
            }
            (mw, hh, false)
        }
    }
}

fn modifier(part: &str) -> Option<&'static str> {
    match part.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some("CTRL"),
        "alt" | "option" | "opt" => Some("ALT"),
        "shift" => Some("SHIFT"),
        "super" | "cmd" | "meta" | "logo" | "win" => Some("LOGO"),
        _ => None,
    }
}

fn key_name(part: &str) -> Option<String> {
    if part.len() == 1 {
        let b = part.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return Some(part.to_ascii_lowercase());
        }
        if b.is_ascii_digit() {
            return Some(part.to_string());
        }
    }

    if part.len() >= 2 && part.len() <= 3 {
        let bytes = part.as_bytes();
        if bytes[0].eq_ignore_ascii_case(&b'f') {
            let rest = &part[1..];
            if rest.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = rest.parse::<u32>() {
                    if (1..=24).contains(&n) {
                        return Some(format!("F{n}"));
                    }
                }
            }
        }
    }

    let name = match part.to_ascii_lowercase().as_str() {
        "space" => "space",
        "tab" => "Tab",
        "enter" | "return" => "Return",
        "esc" | "escape" => "Escape",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page_Up",
        "pagedown" => "Page_Down",
        "insert" => "Insert",
        "delete" => "Delete",
        "backspace" => "BackSpace",
        "plus" => "plus",
        "minus" => "minus",
        "grave" => "grave",
        "`" => "grave",
        "-" => "minus",
        "=" => "equal",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "[" => "bracketleft",
        "]" => "bracketright",
        "\\" => "backslash",
        _ => return None,
    };
    Some(name.to_string())
}

/// Turn a key text such as `Ctrl+Alt+Space` into the GTK accelerator form.
pub fn trigger(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }

    let (mods_text, key_text) = if t.ends_with("++") {
        if t.len() == 2 {
            return None;
        }
        (&t[..t.len() - 2], "plus")
    } else {
        match t.rfind('+') {
            Some(i) => (&t[..i], &t[i + 1..]),
            None => ("", t),
        }
    };

    let mut mods = [false; 4];
    if !mods_text.is_empty() {
        for part in mods_text.split('+') {
            if part.is_empty() {
                return None;
            }
            let m = modifier(part)?;
            match m {
                "CTRL" => mods[0] = true,
                "ALT" => mods[1] = true,
                "SHIFT" => mods[2] = true,
                "LOGO" => mods[3] = true,
                _ => return None,
            }
        }
    }

    let key = key_name(key_text)?;
    let is_f = key.len() >= 2
        && key.as_bytes()[0] == b'F'
        && key[1..].bytes().all(|b| b.is_ascii_digit());
    if !mods[0] && !mods[1] && !mods[3] && !is_f {
        return None;
    }

    let mut out = Vec::new();
    if mods[0] {
        out.push("CTRL");
    }
    if mods[1] {
        out.push("ALT");
    }
    if mods[2] {
        out.push("SHIFT");
    }
    if mods[3] {
        out.push("LOGO");
    }
    out.push(key.as_str());
    Some(out.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("vaanam-quick-test-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn beside_and_size_and_trigger() {
        let mut wrong = Vec::new();

        let cases = [
            (Path::new("/x/vaanam"), PathBuf::from("/x/vaanam-quick")),
            (Path::new("/"), PathBuf::from("/quick")),
        ];
        for (run, want) in cases {
            let got = beside(run);
            if got != want {
                wrong.push(format!("beside({:?}) = {:?}, want {:?}", run, got, want));
            }
        }

        let size_cases: [(&str, &[(i32, i32)], (i32, i32), (i32, i32, bool)); 5] = [
            ("wide", &[(1600, 1000)], (1320, 820), (1600, 550, false)),
            (
                "wide",
                &[(3840, 2160), (1920, 1080)],
                (1320, 820),
                (1920, 594, false),
            ),
            ("max", &[(1600, 1000)], (1320, 820), (1320, 820, true)),
            ("wide", &[], (1320, 820), (1320, 820, false)),
            ("wide", &[(800, 480)], (1320, 820), (800, 320, false)),
        ];
        for (kind, monitors, normal, want) in size_cases {
            let got = size(kind, monitors, normal);
            if got != want {
                wrong.push(format!(
                    "size({:?}, {:?}, {:?}) = {:?}, want {:?}",
                    kind, monitors, normal, got, want
                ));
            }
        }

        let trigger_cases: [(&str, Option<&str>); 12] = [
            ("Ctrl+Alt+Space", Some("CTRL+ALT+space")),
            ("super+`", Some("LOGO+grave")),
            ("F12", Some("F12")),
            ("Shift+F12", Some("SHIFT+F12")),
            ("Shift+A", None),
            ("a", None),
            ("Ctrl+Alt", None),
            ("Alt+Ctrl+j", Some("CTRL+ALT+j")),
            ("Ctrl++", Some("CTRL+plus")),
            ("Hyper+x", None),
            ("", None),
            ("+", None),
        ];
        for (text, want) in trigger_cases {
            let got = trigger(text);
            let want_owned = want.map(|s| s.to_string());
            if got != want_owned {
                wrong.push(format!(
                    "trigger({:?}) = {:?}, want {:?}",
                    text, got, want_owned
                ));
            }
        }

        assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
    }

    #[test]
    fn switch_rules() {
        let mut s = Switch::default();
        assert_eq!(s.ask(0, false, false), Act::Show);
        assert_eq!(s.ask(1000, false, true), Act::Hide);
        assert_eq!(s.ask(2000, false, false), Act::Show);

        let mut s = Switch::default();
        assert_eq!(s.ask(1000, false, false), Act::Show);
        assert_eq!(s.ask(1050, false, false), Act::Nothing);

        let mut s = Switch::default();
        assert_eq!(s.ask(0, false, false), Act::Show);
        assert_eq!(s.ask(1000, true, true), Act::Nothing);

        let mut s = Switch::default();
        assert_eq!(s.ask(0, false, false), Act::Show);
        s.hidden_by_blur(1000);
        assert_eq!(s.ask(1100, false, false), Act::Nothing);
        assert_eq!(s.ask(1600, false, false), Act::Show);

        let mut s = Switch::default();
        assert_eq!(s.ask(0, false, false), Act::Show);
        s.hidden_by_blur(1000);
        assert_eq!(s.ask(1400, false, false), Act::Show);
    }

    #[test]
    fn lock_modes_and_same_process() {
        let d = temp_dir("same");
        let _ = fs::remove_dir_all(&d);

        match take(&d, "a.lock") {
            Take::Got(_lock) => {}
            Take::Held(pid) => panic!("unexpected held by {pid}"),
            Take::Broken(e) => panic!("unexpected broken: {e}"),
        }

        let meta = fs::metadata(&d).expect("dir metadata");
        assert_eq!(meta.mode() & 0o777, 0o700);
        let fmeta = fs::metadata(d.join("a.lock")).expect("file metadata");
        assert_eq!(fmeta.mode() & 0o777, 0o600);

        match take(&d, "a.lock") {
            Take::Held(pid) => assert_eq!(pid, std::process::id() as i32),
            Take::Got(_) => panic!("expected held"),
            Take::Broken(e) => panic!("unexpected broken: {e}"),
        }

        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn lock_child_process() {
        let d = temp_dir("child");
        let _ = fs::remove_dir_all(&d);
        let _ = fs::create_dir_all(&d);

        let mut fds = [0i32; 2];
        // SAFETY: fds points to a live array of two descriptors.
        let r = unsafe { libc::pipe(fds.as_mut_ptr()) };
        assert_eq!(r, 0, "pipe failed");

        // SAFETY: fork takes no arguments; the child only uses async-signal-safe calls.
        let pid = unsafe { libc::fork() };
        assert!(pid >= 0, "fork failed");

        if pid == 0 {
            // SAFETY: the child closes its read end and writes one byte.
            unsafe {
                libc::close(fds[0]);
            }
            let ok = match take(&d, "child.lock") {
                Take::Got(_lock) => {
                    let b = b"1";
                    // SAFETY: fds[1] is the write end of the pipe.
                    unsafe {
                        libc::write(fds[1], b.as_ptr() as *const libc::c_void, 1);
                    }
                    // SAFETY: pause blocks until a signal arrives.
                    unsafe {
                        libc::pause();
                    }
                    true
                }
                _ => {
                    let b = b"0";
                    // SAFETY: fds[1] is the write end of the pipe.
                    unsafe {
                        libc::write(fds[1], b.as_ptr() as *const libc::c_void, 1);
                    }
                    // SAFETY: pause blocks until a signal arrives.
                    unsafe {
                        libc::pause();
                    }
                    false
                }
            };
            let _ = ok;
            // SAFETY: _exit ends the child without running destructors.
            unsafe {
                libc::_exit(0);
            }
        }

        // SAFETY: the parent closes its write end.
        unsafe {
            libc::close(fds[1]);
        }

        let mut pfd = libc::pollfd {
            fd: fds[0],
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: pfd points to a live pollfd; poll reads it.
        let pr = unsafe { libc::poll(&mut pfd, 1, 5000) };
        if pr <= 0 {
            // SAFETY: kill, waitpid and close act on the child and the pipe.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, std::ptr::null_mut(), 0);
                libc::close(fds[0]);
            }
            let _ = fs::remove_dir_all(&d);
            panic!("child did not answer");
        }

        let mut buf = [0u8; 1];
        // SAFETY: buf points to one live byte; fds[0] is the read end.
        let n = unsafe { libc::read(fds[0], buf.as_mut_ptr() as *mut libc::c_void, 1) };
        assert_eq!(n, 1, "child read failed");
        assert_eq!(buf[0], b'1', "child did not get the lock");

        match take(&d, "child.lock") {
            Take::Held(p) => assert_eq!(p, pid),
            Take::Got(_) => panic!("expected held by child"),
            Take::Broken(e) => panic!("unexpected broken: {e}"),
        }
        assert_eq!(who(&d, "child.lock"), Some(pid));

        // SAFETY: kill, waitpid and close act on the child and the pipe.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
            libc::close(fds[0]);
        }

        assert_eq!(who(&d, "child.lock"), None);
        match take(&d, "child.lock") {
            Take::Got(_) => {}
            Take::Held(p) => panic!("expected got, held by {p}"),
            Take::Broken(e) => panic!("unexpected broken: {e}"),
        }

        let _ = fs::remove_dir_all(&d);
    }
}
