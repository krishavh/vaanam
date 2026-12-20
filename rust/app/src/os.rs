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
/// listed. None when nothing was added. An empty `current` gives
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
    if added.is_empty() {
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

pub fn foreground_name(shell_pid: i32) -> Option<String> {
    if is_mac() {
        foreground_name_mac(shell_pid)
    } else {
        foreground_name_linux(shell_pid)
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
}
