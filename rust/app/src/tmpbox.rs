use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
#[cfg(test)]
use std::time::{Duration, Instant};

static FOLDERS: Mutex<Vec<(PathBuf, u32)>> = Mutex::new(Vec::new());
static REGISTER: Once = Once::new();

extern "C" fn sweep() {
    let pid = std::process::id();
    if let Ok(mut guard) = FOLDERS.try_lock() {
        guard.retain(|(path, owner)| {
            if *owner == pid {
                let _ = std::fs::remove_dir_all(path);
                false
            } else {
                true
            }
        });
    }
}

fn same_prefix(path: &Path, prefix: &str, pid: u32) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let base = format!("{}-{}", prefix, pid);
    if name == base {
        return true;
    }
    let Some(rest) = name.strip_prefix(&base) else {
        return false;
    };
    let Some(num) = rest.strip_prefix('-') else {
        return false;
    };
    num.len() == 1 && matches!(num.as_bytes()[0], b'1'..=b'9')
}

fn existing(prefix: &str, pid: u32) -> Option<PathBuf> {
    let guard = FOLDERS.lock().ok()?;
    for (path, owner) in guard.iter() {
        if *owner == pid && same_prefix(path, prefix, pid) {
            return Some(path.clone());
        }
    }
    None
}

fn try_make(path: &Path) -> bool {
    let uid = unsafe { libc::getuid() };
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
                return false;
            }
            if std::fs::remove_dir_all(path).is_err() {
                return false;
            }
        }
        Err(_) => {}
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    builder.create(path).is_ok()
}

/// A new private folder `<temp>/<prefix>-<pid>` (mode 700) that is removed when this process ends through `exit` or the end of main. None when it can not be made. Safe to call more than once: with the same prefix it returns the same folder.
pub fn folder(prefix: &str) -> Option<PathBuf> {
    REGISTER.call_once(|| {
        unsafe {
            libc::atexit(sweep);
        }
    });

    let pid = std::process::id();
    if let Some(path) = existing(prefix, pid) {
        return Some(path);
    }

    let temp = std::env::temp_dir();
    let base = temp.join(format!("{}-{}", prefix, pid));

    if try_make(&base) {
        if let Ok(mut guard) = FOLDERS.lock() {
            guard.push((base.clone(), pid));
        }
        return Some(base);
    }

    for n in 1..=9 {
        let candidate = temp.join(format!("{}-{}-{}", prefix, pid, n));
        if try_make(&candidate) {
            if let Ok(mut guard) = FOLDERS.lock() {
                guard.push((candidate.clone(), pid));
            }
            return Some(candidate);
        }
    }

    None
}

#[cfg(test)]
fn dead_pid(name: &str) -> Option<i32> {
    let rest = name.strip_prefix("vaanam-test-")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<i32>().ok()
}

#[cfg(test)]
fn cleanup_dead(temp: &Path) {
    let uid = unsafe { libc::getuid() };
    let entries = match std::fs::read_dir(temp) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let name = match entry.file_name().into_string() {
            Ok(s) => s,
            Err(_) => continue,
        };
        let Some(pid) = dead_pid(&name) else {
            continue;
        };
        let path = entry.path();
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != uid {
            continue;
        }
        let alive = unsafe { libc::kill(pid, 0) };
        if alive == -1 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}

#[cfg(test)]
extern "C" fn before_main() {
    // SAFETY: This runs before main, when the process has only one thread,
    // so changing the environment is safe.
    let temp = std::env::temp_dir();
    if let Some(dir) = folder("vaanam-test") {
        cleanup_dead(&temp);
        std::env::set_var("TMPDIR", &dir);
    }
}

#[cfg(test)]
#[used]
#[cfg_attr(target_os = "linux", link_section = ".init_array")]
#[cfg_attr(target_os = "macos", link_section = "__DATA,__mod_init_func")]
static BEFORE_MAIN: extern "C" fn() = before_main;

/// In the usual test run: starts this test program again for the ONE test `name` (full path, for example "askbar::tests::x") with `--exact NAME --test-threads 1` and the variable VAANAM_ALONE=1, panics with its output when it failed, and returns false: the caller returns. In that child it returns true: the caller does its work, alone in its process, so GTK sees one thread only.
#[cfg(test)]
pub fn alone(name: &str) -> bool {
    if std::env::var_os("VAANAM_ALONE").is_some() {
        return true;
    }

    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => panic!("current_exe failed: {}", e),
    };

    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--exact")
        .arg(name)
        .arg("--test-threads")
        .arg("1")
        .env("VAANAM_ALONE", "1")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => panic!("spawn failed: {}", e),
    };

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > Duration::from_secs(60) {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("child test timed out");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => panic!("try_wait failed: {}", e),
        }
    };

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => panic!("wait_with_output failed: {}", e),
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{}{}", stdout, stderr);

    if !status.success() || !combined.contains("1 passed") {
        panic!(
            "child test `{}` failed (status {:?}):\n{}",
            name, status, combined
        );
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_is_private_folder() {
        let dir = std::env::temp_dir();
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let expected = format!("vaanam-test-{}", std::process::id());
        assert_eq!(name, expected.as_str());
        assert!(dir.is_dir());
    }

    #[test]
    fn two_calls_same_folder() {
        let a = folder("vaanam-test");
        let b = folder("vaanam-test");
        assert!(a.is_some());
        assert_eq!(a, b);
    }

    #[test]
    fn dead_pid_rule() {
        assert_eq!(dead_pid("vaanam-test-12"), Some(12));
        assert_eq!(dead_pid("vaanam-test-"), None);
        assert_eq!(dead_pid("vaanam-test-12-1"), None);
        assert_eq!(dead_pid("vaanam-test-x"), None);
        assert_eq!(dead_pid("vaanam-unit-12"), None);
    }

    #[test]
    fn child_folder_is_removed() {
        let exe = std::env::current_exe().expect("current_exe");
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--exact")
            .arg("tmpbox::tests::print_folder")
            .arg("--nocapture")
            .env("VAANAM_ALONE", "1");
        let output = cmd.output().expect("run child");
        let text = String::from_utf8_lossy(&output.stdout);
        let mut folder_path = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("FOLDER=") {
                folder_path = Some(PathBuf::from(rest.trim()));
                break;
            }
        }
        let path = folder_path.expect("child printed folder");
        assert!(!path.exists(), "child folder still exists: {:?}", path);
    }

    #[test]
    fn print_folder() {
        if !alone("tmpbox::tests::print_folder") {
            return;
        }
        let dir = std::env::temp_dir();
        println!("FOLDER={}", dir.display());
    }

    #[test]
    fn alone_runs_in_a_process_of_its_own() {
        if !alone("tmpbox::tests::alone_runs_in_a_process_of_its_own") {
            return;
        }
        assert!(std::env::var_os("VAANAM_ALONE").is_some());
        assert_ne!(std::env::temp_dir(), PathBuf::from("/tmp"));
    }
}
