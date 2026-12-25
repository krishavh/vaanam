//! One broken feature must not take the shells with it.
//!
//! GTK calls our closures from C. A panic that reaches C ends the process, and every shell in the
//! window. So the closures run inside `guard`: the error goes to stderr and to the crash log, the
//! feature does nothing this time, and the window goes on. A guard is a net, not a repair: the log
//! says what to repair.
//!
//! The log is `crash.log` in the data folder: private (mode 600), on this machine only, never sent.

use std::cell::Cell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_LOG: u64 = 256 * 1024;
/// A feature that fails at every key press must not fill the disk.
const MAX_ENTRIES: usize = 30;

static ENTRIES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

fn log_path() -> PathBuf {
    crate::focus_data_dir().join("crash.log")
}

fn mark_path() -> PathBuf {
    crate::focus_data_dir().join("crash.mark")
}

fn append(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let full = std::fs::metadata(path).map(|m| m.len() > MAX_LOG).unwrap_or(false);
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).mode(0o600);
    if full {
        opts.write(true).truncate(true);
    } else {
        opts.append(true);
    }
    opts.open(path)?.write_all(text.as_bytes())
}

/// Write every panic to the crash log, then let the old hook print it as before.
pub fn install() {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let held = DEPTH.with(|d| d.get()) > 0;
        if ENTRIES.fetch_add(1, Ordering::Relaxed) < MAX_ENTRIES {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let thread = std::thread::current().name().unwrap_or("-").to_string();
            let text = format!(
                "== {} vaanam {} {} thread={} {}\n{}\n{}\n",
                secs,
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                thread,
                if held { "held" } else { "not-held" },
                info,
                std::backtrace::Backtrace::force_capture()
            );
            let _ = append(&log_path(), &text);
            if !held && thread == "main" {
                let _ = append(&mark_path(), "1");
            }
        }
        old(info);
    }));
}

/// True once after a run that a panic ended.
pub fn ended_by_error() -> bool {
    let p = mark_path();
    p.exists() && std::fs::remove_file(&p).is_ok()
}

/// Run a piece of the window. None when it panicked.
pub fn guard<R>(what: &str, f: impl FnOnce() -> R) -> Option<R> {
    struct Down;
    impl Drop for Down {
        fn drop(&mut self) {
            DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
    DEPTH.with(|d| d.set(d.get() + 1));
    let _down = Down;
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            eprintln!("vaanam-rs: error in: {} (the window goes on, see crash.log)", what);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_holds_a_panic_and_gives_the_value_otherwise() {
        assert_eq!(guard("ok", || 7), Some(7));
        let cell = std::cell::RefCell::new(1);
        let r: Option<()> = guard("bad", || {
            let _held = cell.borrow_mut();
            panic!("test of the guard");
        });
        assert!(r.is_none());
        assert!(cell.try_borrow_mut().is_ok(), "a borrow ends with the panic");
        assert_eq!(DEPTH.with(|d| d.get()), 0);
    }

    #[test]
    fn the_log_is_private_and_stays_small() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vaanam-crash-{}", std::process::id()));
        let p = dir.join("crash.log");
        append(&p, "one\n").unwrap();
        append(&p, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "one\ntwo\n");
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::write(&p, vec![b'x'; MAX_LOG as usize + 1]).unwrap();
        append(&p, "three\n").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "three\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
