//! A second net under the file monitors.
//!
//! The kernel gives each user a limited number of inotify instances. When none is free, a
//! `gio::FileMonitor` is made without an error and never reports anything. So the window also
//! looks at its files itself, every 2 seconds: one `stat` for each file.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gtk4::glib;

#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Stamp {
    there: bool,
    secs: i64,
    nanos: i64,
    size: u64,
    ino: u64,
}

fn stamp(path: &Path) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata(path) {
        Ok(m) => Stamp {
            there: true,
            secs: m.mtime(),
            nanos: m.mtime_nsec(),
            size: m.size(),
            ino: m.ino(),
        },
        Err(_) => Stamp::default(),
    }
}

struct Look {
    paths: Vec<PathBuf>,
    last: Vec<Stamp>,
}

impl Look {
    fn new(paths: Vec<PathBuf>) -> Look {
        let last = paths.iter().map(|p| stamp(p)).collect();
        Look { paths, last }
    }

    fn changed(&mut self) -> bool {
        let mut any = false;
        for (i, p) in self.paths.iter().enumerate() {
            let now = stamp(p);
            if now != self.last[i] {
                self.last[i] = now;
                any = true;
            }
        }
        any
    }
}

fn every_ms(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.parse::<u64>().ok()) {
        Some(n) if (50..=60000).contains(&n) => n,
        _ => 2000,
    }
}

pub(crate) fn watch(paths: Vec<PathBuf>, on_change: impl Fn() + 'static) {
    let ms = every_ms(std::env::var("VAANAM_WATCH_MS").ok().as_deref());
    let look = RefCell::new(Look::new(paths));
    crate::timers::timeout_add_local(Duration::from_millis(ms), move || {
        if look.borrow_mut().changed() {
            crate::crash::guard("watch", &on_change);
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vaanam-watch-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn every_ms_cases() {
        assert_eq!(every_ms(None), 2000);
        assert_eq!(every_ms(Some("")), 2000);
        assert_eq!(every_ms(Some("abc")), 2000);
        assert_eq!(every_ms(Some("49")), 2000);
        assert_eq!(every_ms(Some("50")), 50);
        assert_eq!(every_ms(Some("60000")), 60000);
        assert_eq!(every_ms(Some("60001")), 2000);
    }

    #[test]
    fn a_stamp_sees_the_changes() {
        let d = dir("stamp");
        let f = d.join("a.txt");
        std::fs::write(&f, b"hello").unwrap();
        let mut look = Look::new(vec![f.clone()]);
        assert!(!look.changed());
        std::fs::write(&f, b"hello world").unwrap();
        assert!(look.changed());
        assert!(!look.changed());
        let tmp = d.join("b.txt");
        std::fs::write(&tmp, b"hello world").unwrap();
        std::fs::rename(&tmp, &f).unwrap();
        assert!(look.changed());
        assert!(!look.changed());
        std::fs::remove_file(&f).unwrap();
        assert!(look.changed());
        std::fs::write(&f, b"hello world").unwrap();
        assert!(look.changed());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_path_that_never_exists_is_false() {
        let d = dir("never");
        let mut look = Look::new(vec![d.join("nope")]);
        assert!(!look.changed());
        let _ = std::fs::remove_dir_all(&d);
    }
}
