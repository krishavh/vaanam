//! Questions to the disk with a time limit.
//!
//! A network folder that stopped answering blocks `stat` and `readdir` for minutes. On the thread of
//! the window that froze all tabs. Here the question runs in a thread; after 150 ms the window goes
//! on without an answer, and asks nothing more about that folder until the thread comes back.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

const LIMIT: Duration = Duration::from_millis(150);

fn stuck() -> MutexGuard<'static, HashSet<String>> {
    static STUCK: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    STUCK.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(|p| p.into_inner())
}

/// True for a folder that does not answer, and for everything below it.
fn is_stuck(path: &str) -> bool {
    stuck().iter().any(|s| path.strip_prefix(s.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/') || s.ends_with('/')))
}

/// Run `f` on `path`. None when the disk does not answer in time.
pub fn ask<T: Send + 'static>(path: &str, f: impl FnOnce(&str) -> T + Send + 'static) -> Option<T> {
    ask_for(path, LIMIT, f)
}

fn ask_for<T: Send + 'static>(path: &str, limit: Duration, f: impl FnOnce(&str) -> T + Send + 'static) -> Option<T> {
    if is_stuck(path) {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let done = Arc::new(Mutex::new(false));
    let (done_t, path_t) = (done.clone(), path.to_string());
    std::thread::Builder::new()
        .name("disk".to_string())
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&path_t)));
            *done_t.lock().unwrap_or_else(|p| p.into_inner()) = true;
            stuck().remove(&path_t);
            if let Ok(r) = r {
                let _ = tx.send(r);
            }
        })
        .ok()?;
    match rx.recv_timeout(limit) {
        Ok(r) => Some(r),
        Err(_) => {
            // The lock of `done` makes sure that a thread that ends right now is not marked for ever.
            let done = done.lock().unwrap_or_else(|p| p.into_inner());
            if !*done {
                stuck().insert(path.to_string());
                eprintln!("vaanam-rs: a folder does not answer, going on without it");
            }
            None
        }
    }
}

pub fn is_dir(path: &str) -> bool {
    ask(path, |p| std::path::Path::new(p).is_dir()).unwrap_or(false)
}

/// Is this entry a folder? A link to a folder is one too.
pub fn entry_is_dir(e: &std::fs::DirEntry) -> bool {
    match e.file_type() {
        // Its own short question: a link to a dead network folder must not make its parent look dead.
        Ok(t) if t.is_symlink() => {
            ask_for(&e.path().to_string_lossy(), Duration::from_millis(40), |p| std::path::Path::new(p).is_dir()).unwrap_or(false)
        }
        Ok(t) => t.is_dir(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_in_time_comes_through() {
        assert_eq!(ask("/", |p| p.len()), Some(1));
        assert!(is_dir("/"));
        assert!(!is_dir("/no/such/folder"));
    }

    #[test]
    fn a_folder_that_hangs_costs_one_wait_and_comes_back() {
        let dir = "/test-hang/nas";
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let short = Duration::from_millis(20);
        assert_eq!(ask_for(dir, short, move |_| { let _ = rx.recv(); 1 }), None);
        let t = std::time::Instant::now();
        assert_eq!(ask("/test-hang/nas/deeper", |_| 1), None);
        assert!(t.elapsed() < Duration::from_millis(15), "no second wait");
        assert_eq!(ask("/test-hang/nas2", |_| 1), Some(1));
        tx.send(()).unwrap();
        for _ in 0..200 {
            if !is_stuck(dir) { break; }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(ask(dir, |_| 2), Some(2));
    }
}
