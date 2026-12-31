//! OS-specific helpers: runtime OS detection, process cwd and foreground name.

use std::ffi::{c_int, c_void};
use std::path::Path;
use std::sync::OnceLock;

use libloading::Library;

pub fn is_mac() -> bool {
    if let Ok(v) = std::env::var("VAANAM_TEST_OS") {
        if !v.is_empty() {
            return v.eq_ignore_ascii_case("macos");
        }
    }
    cfg!(target_os = "macos")
}

/// The path of this program. After an update in place Linux says "/path/vaanam (deleted)" for a window that is still
/// open; the new program is at the path without that word.
pub fn exe() -> std::io::Result<std::path::PathBuf> {
    let path = std::env::current_exe()?;
    Ok(without_deleted(&path).filter(|p| p.is_file()).unwrap_or(path))
}

fn without_deleted(path: &Path) -> Option<std::path::PathBuf> {
    path.to_str()?.strip_suffix(" (deleted)").map(Into::into)
}

/// glibc makes one memory arena for each thread, and each tab has a relay thread: 20 tabs took 5 MB more.
/// Ask glibc for at most 2 arenas. Does nothing when the user set MALLOC_ARENA_MAX, and on a libc without `mallopt`.
pub fn few_arenas() {
    if std::env::var_os("MALLOC_ARENA_MAX").is_some() {
        return;
    }
    // SAFETY: dlsym with a valid handle and a NUL-terminated name; the symbol is only called with the
    // documented mallopt signature.
    let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"mallopt".as_ptr()) };
    if sym.is_null() {
        return;
    }
    // SAFETY: sym is a non-null pointer to mallopt, which takes two ints and returns an int.
    let f: extern "C" fn(libc::c_int, libc::c_int) -> libc::c_int =
        unsafe { std::mem::transmute(sym) };
    // M_ARENA_MAX is -8, the value 2 is the number of arenas.
    f(-8, 2);
}

pub fn default_font() -> &'static str {
    if is_mac() {
        "Menlo 13"
    } else {
        "Ubuntu Mono 13"
    }
}

/// The PATH value a GUI-started app should use on the Mac: `current` with each of
/// `/opt/homebrew/bin`, `/opt/homebrew/sbin`, `/usr/local/bin`, `$HOME/.local/bin`,
/// `$HOME/.cargo/bin` appended when `exists(dir)` is true and the folder is not in
/// `current` yet (compare whole entries, a trailing `/` is the same folder). Order as
/// listed. None when nothing was added and `current` is not empty. An empty `current` gives
/// `/usr/bin:/bin:/usr/sbin:/sbin` followed by the found folders, so system
/// folders stay first.
pub fn mac_path_fix(current: &str, home: &str, exists: &dyn Fn(&str) -> bool) -> Option<String> {
    let norm = |e: &str| e.trim_end_matches('/').to_string();
    let mut seen: Vec<String> = Vec::new();
    for e in current.split(':') {
        if e.is_empty() {
            continue;
        }
        let n = norm(e);
        if !n.is_empty() && !seen.contains(&n) {
            seen.push(n);
        }
    }
    let candidates = [
        "/opt/homebrew/bin".to_string(),
        "/opt/homebrew/sbin".to_string(),
        "/usr/local/bin".to_string(),
        format!("{}/.local/bin", home),
        format!("{}/.cargo/bin", home),
    ];
    let mut added: Vec<String> = Vec::new();
    for c in candidates.iter() {
        if !exists(c) {
            continue;
        }
        let n = norm(c);
        if seen.contains(&n) {
            continue;
        }
        seen.push(n);
        added.push(c.clone());
    }
    if added.is_empty() && !current.trim().is_empty() {
        return None;
    }
    let mut out: Vec<String> = if current.trim().is_empty() {
        vec![
            "/usr/bin".to_string(),
            "/bin".to_string(),
            "/usr/sbin".to_string(),
            "/sbin".to_string(),
        ]
    } else {
        current
            .split(':')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_string())
            .collect()
    };
    out.extend(added);
    Some(out.join(":"))
}

/// Calls `mac_path_fix` with the real PATH, HOME and file system when `is_mac()`, and sets
/// PATH for this process. Returns the folders added (for one log line). Does nothing on
/// Linux.
pub fn fix_gui_path() -> Vec<String> {
    if !is_mac() {
        return Vec::new();
    }
    let current = std::env::var("PATH").unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let exists = |p: &str| Path::new(p).is_dir();
    let fixed = match mac_path_fix(&current, &home, &exists) {
        Some(f) => f,
        None => return Vec::new(),
    };
    let cur_norm: Vec<String> = current
        .split(':')
        .filter(|e| !e.is_empty())
        .map(|e| e.trim_end_matches('/').to_string())
        .collect();
    let added: Vec<String> = fixed
        .split(':')
        .filter(|e| !e.is_empty())
        .filter(|e| !cur_norm.contains(&e.trim_end_matches('/').to_string()))
        .map(|e| e.to_string())
        .collect();
    std::env::set_var("PATH", &fixed);
    added
}

// ------------------------------------------------------------------ Linux

fn foreground_name_linux(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
    let idx = stat.rfind(')')?;
    let rest = &stat[idx + 1..];
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let tpgid: i32 = fields.get(5)?.parse().ok()?;
    if tpgid <= 0 {
        return None;
    }
    let cmdline = std::fs::read(format!("/proc/{}/cmdline", tpgid)).ok()?;
    let end = cmdline.iter().position(|&b| b == 0).unwrap_or(cmdline.len());
    let first = String::from_utf8_lossy(&cmdline[..end]).into_owned();
    if first.is_empty() {
        return None;
    }
    let base = Path::new(&first)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    if base.is_empty() {
        None
    } else {
        Some(base)
    }
}

fn pid_cwd_linux(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    let p = std::fs::read_link(format!("/proc/{}/cwd", pid)).ok()?;
    p.to_str().map(|s| s.to_string())
}

// ------------------------------------------------------------------ macOS

struct LibWrap(Library);
unsafe impl Send for LibWrap {}
unsafe impl Sync for LibWrap {}

static LIBPROC: OnceLock<Option<LibWrap>> = OnceLock::new();

fn libproc() -> Option<&'static Library> {
    LIBPROC
        .get_or_init(|| {
            // SAFETY: opening a system library by absolute path; no symbols are called here.
            unsafe { Library::new("/usr/lib/libproc.dylib") }
                .ok()
                .map(LibWrap)
        })
        .as_ref()
        .map(|w| &w.0)
}

type ProcPidinfoFn = unsafe extern "C" fn(c_int, c_int, u64, *mut c_void, c_int) -> c_int;
type ProcNameFn = unsafe extern "C" fn(c_int, *mut c_void, u32) -> c_int;

fn proc_pidinfo_fn(lib: &Library) -> Option<ProcPidinfoFn> {
    // SAFETY: symbol lookup in a loaded library; the symbol is only called with the
    // documented proc_pidinfo signature.
    let sym: libloading::Symbol<ProcPidinfoFn> =
        unsafe { lib.get(b"proc_pidinfo\0") }.ok()?;
    Some(*sym)
}

fn proc_name_fn(lib: &Library) -> Option<ProcNameFn> {
    // SAFETY: symbol lookup in a loaded library; the symbol is only called with the
    // documented proc_name signature.
    let sym: libloading::Symbol<ProcNameFn> =
        unsafe { lib.get(b"proc_name\0") }.ok()?;
    Some(*sym)
}

fn pid_cwd_mac(pid: i32) -> Option<String> {
    if pid <= 0 {
        return None;
    }
    let lib = libproc()?;
    let f = proc_pidinfo_fn(lib)?;
    let mut buf = [0u8; 2352];
    // SAFETY: proc_pidinfo writes at most 2352 bytes into buf.
    let n = unsafe { f(pid as c_int, 9, 0, buf.as_mut_ptr() as *mut c_void, 2352) };
    if n != 2352 {
        return None;
    }
    let slice = &buf[152..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    if end == 0 {
        return None;
    }
    let s = String::from_utf8_lossy(&slice[..end]).into_owned();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn tpgid_mac(pid: i32) -> Option<i32> {
    if pid <= 0 {
        return None;
    }
    let lib = libproc()?;
    let f = proc_pidinfo_fn(lib)?;
    let mut buf = [0u8; 136];
    // SAFETY: proc_pidinfo writes at most 136 bytes into buf.
    let n = unsafe { f(pid as c_int, 3, 0, buf.as_mut_ptr() as *mut c_void, 136) };
    if n != 136 {
        return None;
    }
    let tpgid = u32::from_ne_bytes([buf[112], buf[113], buf[114], buf[115]]);
    if tpgid == 0 {
        return None;
    }
    Some(tpgid as i32)
}

fn foreground_name_mac(shell_pid: i32) -> Option<String> {
    let tpgid = tpgid_mac(shell_pid)?;
    let lib = libproc()?;
    let f = proc_name_fn(lib)?;
    let mut buf = [0u8; 64];
    // SAFETY: proc_name writes at most 64 bytes into buf.
    let n = unsafe { f(tpgid as c_int, buf.as_mut_ptr() as *mut c_void, 64) };
    if n <= 0 {
        return None;
    }
    let len = (n as usize).min(64);
    let end = buf[..len].iter().position(|&b| b == 0).unwrap_or(len);
    if end == 0 {
        return None;
    }
    let s = String::from_utf8_lossy(&buf[..end]).into_owned();
    let s = s.strip_prefix('-').unwrap_or(&s).to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

// ------------------------------------------------------------------ public

pub fn pid_cwd(pid: i32) -> Option<String> {
    if is_mac() {
        pid_cwd_mac(pid)
    } else {
        pid_cwd_linux(pid)
    }
}

/// The process group that has the terminal of this shell now. The pid of the shell itself = it waits.
pub fn foreground_pid(shell_pid: i32) -> Option<i32> {
    if is_mac() {
        return tpgid_mac(shell_pid);
    }
    if shell_pid <= 0 {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", shell_pid)).ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(5)?.parse().ok().filter(|p| *p > 0)
}

/// True when `name` is a program: a path to a file, or a name in PATH.
pub fn has_program(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    !name.is_empty()
        && std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

pub fn foreground_name(shell_pid: i32) -> Option<String> {
    if is_mac() {
        foreground_name_mac(shell_pid)
    } else {
        foreground_name_linux(shell_pid)
    }
}

/// True when the terminal behind `fd` is in raw mode (ICANON off).
/// `tcgetattr` on the master of a pty gives the settings of its other side.
pub fn raw_mode(fd: std::os::fd::RawFd) -> bool {
    if fd < 0 {
        return false;
    }
    let mut t = std::mem::MaybeUninit::<libc::termios>::uninit();
    // SAFETY: tcgetattr writes into the provided termios struct.
    let rc = unsafe { libc::tcgetattr(fd, t.as_mut_ptr()) };
    if rc != 0 {
        return false;
    }
    // SAFETY: tcgetattr succeeded, so t is initialized.
    let t = unsafe { t.assume_init() };
    (t.c_lflag & libc::ICANON) == 0
}

/// The key that takes the answer for plain words (and asks the AI): Ctrl+Enter, on a Mac Cmd+Enter.
/// Shift+Enter on a Mac is the second way; it goes to the program when there is nothing to take.
pub fn takes_answer(mac: bool, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> bool {
    if mac {
        // Ctrl+Enter was the key before 0.9.4. For fingers that remember it, it must not run the plain words.
        (cmd != ctrl) && !shift && !alt
    } else {
        ctrl && !shift && !alt && !cmd
    }
}

/// Its sign in the hints.
pub fn answer_sign() -> &'static str {
    if is_mac() { "\u{2318}\u{23ce}" } else { "\u{2303}\u{23ce}" }
}

/// Bytes for the shell for a macOS text key, or None when the key is not one.
/// `key` is the lower-case key name of `normalize_key` in main.rs:
/// "left", "right", "backspace", "delete".
pub fn mac_text_key(
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> Option<&'static str> {
    if ctrl || shift {
        return None;
    }
    if alt && cmd {
        return None;
    }
    if !alt && !cmd {
        return None;
    }
    match key {
        "left" => {
            if alt {
                Some("\x1bb")
            } else {
                Some("\x01")
            }
        }
        "right" => {
            if alt {
                Some("\x1bf")
            } else {
                Some("\x05")
            }
        }
        "backspace" => {
            if alt {
                Some("\x1b\x7f")
            } else {
                Some("\x15")
            }
        }
        "delete" => {
            if alt {
                Some("\x1bd")
            } else {
                None
            }
        }
        _ => None,
    }
}

/// True when the modifiers mean "move to the pane in that direction".
/// Linux: Alt alone. macOS with text keys on: Cmd+Option. macOS with text keys off: Alt alone
/// (the old behaviour) or Cmd+Option.
pub fn pane_nav_mods(
    mac: bool,
    text_keys: bool,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> bool {
    if ctrl || shift {
        return false;
    }
    if !mac {
        return alt && !cmd;
    }
    if text_keys {
        alt && cmd
    } else {
        alt
    }
}

/// Pure decision for the open-file limit: only macOS lowers it, and only when
/// the soft limit is above 10240. The target never exceeds the hard limit.
fn nofile_target(cur: u64, max: u64, mac: bool) -> Option<u64> {
    if !mac {
        return None;
    }
    if cur <= 10240 {
        return None;
    }
    Some(10240.min(max))
}

/// macOS: lower the soft limit of open files to 10240 when it is higher.
/// Returns Some((old, new)) when it changed the limit. Linux: does nothing,
/// returns None.
pub fn clamp_nofile() -> Option<(u64, u64)> {
    if !is_mac() {
        return None;
    }
    let mut rl = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes into the provided rlimit struct.
    let rc = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut rl) };
    if rc != 0 {
        return None;
    }
    let cur = rl.rlim_cur as u64;
    let max = rl.rlim_max as u64;
    let target = nofile_target(cur, max, true)?;
    let new_rl = libc::rlimit {
        rlim_cur: target as libc::rlim_t,
        rlim_max: rl.rlim_max,
    };
    // SAFETY: setrlimit reads the provided rlimit struct.
    let rc = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &new_rl) };
    if rc != 0 {
        return None;
    }
    Some((cur, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cwd_of_self() {
        let pid = std::process::id() as i32;
        let cwd = pid_cwd(pid);
        assert!(cwd.is_some());
        let cur = std::env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(|s| s.to_string()));
        assert_eq!(cwd, cur);
    }

    #[test]
    fn foreground_of_one_no_panic() {
        let _ = foreground_name(1);
    }

    #[test]
    fn mac_cwd_on_linux_none() {
        if !cfg!(target_os = "macos") {
            assert!(pid_cwd_mac(1).is_none());
        }
    }

    #[test]
    fn default_font_nonempty() {
        assert!(!default_font().is_empty());
    }

    #[test]
    fn few_arenas_twice_does_not_crash() {
        few_arenas();
        few_arenas();
    }

    #[test]
    fn nofile_target_rules() {
        assert_eq!(nofile_target(1048576, u64::MAX, true), Some(10240));
        assert_eq!(nofile_target(256, u64::MAX, true), None);
        assert_eq!(nofile_target(1048576, 4096, true), Some(4096));
        assert_eq!(nofile_target(1048576, u64::MAX, false), None);
    }

    #[test]
    fn mac_path_fix_dock_path_adds_homebrew() {
        let exists = |p: &str| p == "/opt/homebrew/bin" || p == "/opt/homebrew/sbin";
        let got = mac_path_fix("/usr/bin:/bin:/usr/sbin:/sbin", "/Users/u", &exists);
        assert_eq!(
            got,
            Some(
                "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/opt/homebrew/sbin".to_string()
            )
        );
    }

    #[test]
    fn mac_path_fix_already_present_none() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("/opt/homebrew/bin:/usr/bin", "/Users/u", &exists);
        assert_eq!(got, None);
    }

    #[test]
    fn mac_path_fix_trailing_slash_same() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("/opt/homebrew/bin/:/usr/bin", "/Users/u", &exists);
        assert_eq!(got, None);
    }

    #[test]
    fn mac_path_fix_empty_path() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("", "/Users/u", &exists);
        assert_eq!(
            got,
            Some("/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin".to_string())
        );
    }

    // Empty PATH and no Homebrew folders returns None
    #[test]
    fn mac_path_fix_empty_path_no_candidates_gives_system_dirs() {
        let exists = |_p: &str| false;
        let got = mac_path_fix("", "/Users/u", &exists);
        assert_eq!(
            got,
            Some("/usr/bin:/bin:/usr/sbin:/sbin".to_string())
        );
    }

    #[test]
    fn mac_path_fix_nothing_exists_none() {
        let exists = |_p: &str| false;
        let got = mac_path_fix("/usr/bin:/bin", "/Users/u", &exists);
        assert_eq!(got, None);
    }

    #[test]
    fn mac_path_fix_home_dirs() {
        let exists = |p: &str| p == "/Users/u/.local/bin" || p == "/Users/u/.cargo/bin";
        let got = mac_path_fix("/usr/bin", "/Users/u", &exists);
        assert_eq!(
            got,
            Some("/usr/bin:/Users/u/.local/bin:/Users/u/.cargo/bin".to_string())
        );
    }

    #[test]
    fn mac_path_fix_empty_home_uses_root_dot_dirs() {
        let exists = |p: &str| p == "/.local/bin" || p == "/.cargo/bin";
        let got = mac_path_fix("", "", &exists);
        assert_eq!(
            got,
            Some("/usr/bin:/bin:/usr/sbin:/sbin:/.local/bin:/.cargo/bin".to_string())
        );
    }

    #[test]
    fn mac_path_fix_non_ascii_home() {
        let home = format!(
            "/Users/{}/{}",
            "\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}",
            "\u{1f600}"
        );
        let want = format!("{}/.local/bin", home);
        let exists = |p: &str| p == want;
        let got = mac_path_fix("/usr/bin", &home, &exists);
        assert_eq!(got, Some(format!("/usr/bin:{}", want)));
    }

    #[test]
    fn mac_path_fix_very_long_current() {
        let mut parts: Vec<String> = Vec::new();
        for i in 0..500 {
            parts.push(format!("/d{}", i));
        }
        let current = parts.join(":");
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix(&current, "/Users/u", &exists);
        let want = format!("{}:/opt/homebrew/bin", current);
        assert_eq!(got, Some(want));
    }

    #[test]
    fn mac_path_fix_repeated_calls_same() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let a = mac_path_fix("/usr/bin", "/Users/u", &exists);
        let b = mac_path_fix("/usr/bin", "/Users/u", &exists);
        assert_eq!(a, b);
        assert!(a.is_some());
    }

    #[test]
    fn mac_path_fix_duplicate_current_entries_kept() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("/usr/bin:/usr/bin", "/Users/u", &exists);
        assert_eq!(
            got,
            Some("/usr/bin:/usr/bin:/opt/homebrew/bin".to_string())
        );
    }

    #[test]
    fn mac_path_fix_empty_entries_dropped() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("::/usr/bin::", "/Users/u", &exists);
        assert_eq!(got, Some("/usr/bin:/opt/homebrew/bin".to_string()));
    }

    #[test]
    fn mac_path_fix_multiple_trailing_slashes_same() {
        let exists = |p: &str| p == "/opt/homebrew/bin";
        let got = mac_path_fix("/opt/homebrew/bin///:/usr/bin", "/Users/u", &exists);
        assert_eq!(got, None);
    }

    #[test]
    fn mac_path_fix_all_candidates_in_order() {
        let exists = |_p: &str| true;
        let got = mac_path_fix("/usr/bin", "/Users/u", &exists);
        assert_eq!(
            got,
            Some(
                "/usr/bin:/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/Users/u/.local/bin:/Users/u/.cargo/bin"
                    .to_string()
            )
        );
    }

    #[test]
    fn mac_path_fix_exists_queried_in_order() {
        use std::cell::RefCell;
        let calls = RefCell::new(Vec::new());
        let exists = |p: &str| {
            calls.borrow_mut().push(p.to_string());
            false
        };
        let got = mac_path_fix("/usr/bin", "/Users/u", &exists);
        assert_eq!(got, None);
        assert_eq!(
            *calls.borrow(),
            vec![
                "/opt/homebrew/bin".to_string(),
                "/opt/homebrew/sbin".to_string(),
                "/usr/local/bin".to_string(),
                "/Users/u/.local/bin".to_string(),
                "/Users/u/.cargo/bin".to_string(),
            ]
        );
    }

    #[test]
    fn nofile_target_boundary_10240() {
        assert_eq!(nofile_target(10240, u64::MAX, true), None);
        assert_eq!(nofile_target(10241, u64::MAX, true), Some(10240));
    }

    #[test]
    fn nofile_target_hard_limit_zero() {
        assert_eq!(nofile_target(1048576, 0, true), Some(0));
    }

    #[test]
    fn nofile_target_hard_limit_below_target() {
        assert_eq!(nofile_target(1048576, 10239, true), Some(10239));
    }

    #[test]
    fn nofile_target_cur_zero() {
        assert_eq!(nofile_target(0, u64::MAX, true), None);
    }

    #[test]
    fn nofile_target_mac_false_large() {
        assert_eq!(nofile_target(u64::MAX, u64::MAX, false), None);
    }

    #[test]
    fn pid_cwd_nonpositive_none() {
        assert_eq!(pid_cwd(0), None);
        assert_eq!(pid_cwd(-1), None);
    }

    #[test]
    fn pid_cwd_huge_pid_none() {
        assert_eq!(pid_cwd(i32::MAX), None);
    }

    #[test]
    fn foreground_name_nonpositive_none() {
        assert_eq!(foreground_name(0), None);
        assert_eq!(foreground_name(-1), None);
    }

    #[test]
    fn foreground_name_huge_pid_none() {
        assert_eq!(foreground_name(i32::MAX), None);
    }

    #[test]
    fn default_font_known_values() {
        let f = default_font();
        assert!(f == "Menlo 13" || f == "Ubuntu Mono 13");
    }

    #[test]
    fn own_path_after_an_update() {
        assert_eq!(without_deleted(Path::new("/a b/vaanam (deleted)")), Some("/a b/vaanam".into()));
        assert_eq!(without_deleted(Path::new("/a b/vaanam")), None);
        assert!(exe().unwrap().is_file());
    }

    #[test]
    fn fix_gui_path_linux_empty() {
        if !is_mac() {
            assert!(fix_gui_path().is_empty());
        }
    }

    #[test]
    fn clamp_nofile_linux_none() {
        if !is_mac() {
            assert_eq!(clamp_nofile(), None);
        }
    }

    #[test]
    fn raw_mode_pty() {
        let mut master: c_int = -1;
        let mut slave: c_int = -1;
        // SAFETY: openpty fills the two descriptors.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0);
        assert!(!raw_mode(master));
        let mut t = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: tcgetattr writes into t.
        assert_eq!(unsafe { libc::tcgetattr(slave, t.as_mut_ptr()) }, 0);
        let mut t = unsafe { t.assume_init() };
        // SAFETY: cfmakeraw modifies the struct.
        unsafe { libc::cfmakeraw(&mut t) };
        // SAFETY: tcsetattr reads the struct.
        assert_eq!(unsafe { libc::tcsetattr(slave, libc::TCSANOW, &t) }, 0);
        assert!(raw_mode(master));
        assert!(!raw_mode(-1));
        // SAFETY: closing the descriptors we opened.
        unsafe {
            libc::close(master);
            libc::close(slave);
        }
    }

    #[test]
    fn mac_text_key_option_left() {
        assert_eq!(mac_text_key("left", false, false, true, false), Some("\x1bb"));
    }

    #[test]
    fn mac_text_key_option_right() {
        assert_eq!(mac_text_key("right", false, false, true, false), Some("\x1bf"));
    }

    #[test]
    fn mac_text_key_option_backspace() {
        assert_eq!(
            mac_text_key("backspace", false, false, true, false),
            Some("\x1b\x7f")
        );
    }

    #[test]
    fn mac_text_key_option_delete() {
        assert_eq!(mac_text_key("delete", false, false, true, false), Some("\x1bd"));
    }

    #[test]
    fn mac_text_key_cmd_left() {
        assert_eq!(mac_text_key("left", false, false, false, true), Some("\x01"));
    }

    #[test]
    fn mac_text_key_cmd_right() {
        assert_eq!(mac_text_key("right", false, false, false, true), Some("\x05"));
    }

    #[test]
    fn mac_text_key_cmd_backspace() {
        assert_eq!(
            mac_text_key("backspace", false, false, false, true),
            Some("\x15")
        );
    }

    #[test]
    fn mac_text_key_left_all_modifiers() {
        for &ctrl in &[false, true] {
            for &shift in &[false, true] {
                for &alt in &[false, true] {
                    for &cmd in &[false, true] {
                        let got = mac_text_key("left", ctrl, shift, alt, cmd);
                        let want = if !ctrl && !shift && alt && !cmd {
                            Some("\x1bb")
                        } else if !ctrl && !shift && !alt && cmd {
                            Some("\x01")
                        } else {
                            None
                        };
                        assert_eq!(
                            got, want,
                            "ctrl={} shift={} alt={} cmd={}",
                            ctrl, shift, alt, cmd
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn mac_text_key_unknown_keys() {
        for key in ["up", "down", "a", "", "Left"] {
            assert_eq!(mac_text_key(key, false, false, true, false), None);
            assert_eq!(mac_text_key(key, false, false, false, true), None);
        }
    }

    #[test]
    fn pane_nav_mods_linux_alt() {
        assert!(pane_nav_mods(false, true, false, false, true, false));
        assert!(pane_nav_mods(false, false, false, false, true, false));
    }

    #[test]
    fn pane_nav_mods_linux_alt_cmd_false() {
        assert!(!pane_nav_mods(false, true, false, false, true, true));
        assert!(!pane_nav_mods(false, false, false, false, true, true));
    }

    #[test]
    fn pane_nav_mods_mac_text_keys_on() {
        assert!(!pane_nav_mods(true, true, false, false, true, false));
        assert!(pane_nav_mods(true, true, false, false, true, true));
        assert!(!pane_nav_mods(true, true, false, false, false, true));
    }

    #[test]
    fn pane_nav_mods_mac_text_keys_off() {
        assert!(pane_nav_mods(true, false, false, false, true, false));
        assert!(pane_nav_mods(true, false, false, false, true, true));
        assert!(!pane_nav_mods(true, false, false, false, false, true));
    }

    #[test]
    fn pane_nav_mods_ctrl_shift_false() {
        assert!(!pane_nav_mods(false, true, true, false, true, false));
        assert!(!pane_nav_mods(false, true, false, true, true, false));
        assert!(!pane_nav_mods(true, true, true, false, true, true));
        assert!(!pane_nav_mods(true, true, false, true, true, true));
    }

    #[test]
    fn the_answer_key_is_cmd_enter_on_a_mac() {
        assert!(takes_answer(true, false, false, false, true));
        assert!(takes_answer(true, true, false, false, false), "the old key still works");
        assert!(takes_answer(false, true, false, false, false));
        assert!(!takes_answer(false, false, false, false, true));
        assert!(!takes_answer(true, false, true, false, true) && !takes_answer(false, true, true, false, false));
    }
}
