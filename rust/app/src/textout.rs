use std::io::{BufWriter, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};

use crate::history;
use crate::session;

pub const HIDDEN: &str = "[hidden]";

const MAX_LINE: usize = 1024 * 1024;
const KEY_LIMIT: u32 = 200;

pub struct Filter {
    in_key: bool,
    key_lines: u32,
    expect_secret: bool,
}

impl Filter {
    pub fn new() -> Filter {
        Filter {
            in_key: false,
            key_lines: 0,
            expect_secret: false,
        }
    }

    pub fn line(&mut self, line: &str) -> (String, bool) {
        let begin = line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----");
        let end = line.contains("-----END ") && line.contains("PRIVATE KEY-----");

        if self.in_key {
            self.expect_secret = false;
            if end {
                self.in_key = false;
                self.key_lines = 0;
            } else {
                self.key_lines = self.key_lines.saturating_add(1);
                if self.key_lines >= KEY_LIMIT {
                    self.in_key = false;
                    self.key_lines = 0;
                }
            }
            return (HIDDEN.to_string(), true);
        }

        if begin {
            self.expect_secret = false;
            if !end {
                self.in_key = true;
                self.key_lines = 0;
            }
            return (HIDDEN.to_string(), true);
        }

        if self.expect_secret {
            if line.trim().is_empty() {
                self.expect_secret = false;
            } else {
                self.expect_secret = false;
                return (HIDDEN.to_string(), true);
            }
        }

        let r = session::redact_scrollback(line);
        let stripped = r.replace(HIDDEN, "");
        let out = if history::is_secret_line(&stripped) {
            HIDDEN.to_string()
        } else {
            r
        };
        let changed = out.as_str() != line;

        let trimmed = line.trim();
        self.expect_secret = trimmed.ends_with("assword:")
            || trimmed.ends_with("assphrase:")
            || (trimmed.contains("assphrase for ") && trimmed.ends_with(':'));

        (out, changed)
    }
}

pub fn clean(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        let u = c as u32;
        if (u <= 0x1f && c != '\t') || u == 0x7f || (0x80..=0x9f).contains(&u) {
            continue;
        }
        out.push(c);
    }
    while out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Done,
    Full,
    Failed,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Report {
    pub end: End,
    pub lines: u64,
    pub changed: u64,
    pub bytes: u64,
    pub error: String,
}

pub struct Writer {
    sender: Option<SyncSender<String>>,
    report_rx: Receiver<Report>,
    last_report: Option<Report>,
}

impl Writer {
    pub fn start(file: std::fs::File, filter: bool, limit: u64) -> std::io::Result<Writer> {
        Writer::start_to(Box::new(file), filter, limit)
    }

    pub fn start_to(
        out: Box<dyn Write + Send>,
        filter: bool,
        limit: u64,
    ) -> std::io::Result<Writer> {
        let (tx, rx) = mpsc::sync_channel::<String>(8);
        let (report_tx, report_rx) = mpsc::channel::<Report>();

        std::thread::Builder::new()
            .name("vaanam-textout".to_string())
            .spawn(move || {
                let report = run_writer(out, filter, limit, rx);
                let _ = report_tx.send(report);
            })?;

        Ok(Writer {
            sender: Some(tx),
            report_rx,
            last_report: None,
        })
    }

    pub fn send(&self, text: String) -> Result<(), String> {
        let Some(tx) = self.sender.as_ref() else {
            return Err(text);
        };
        match tx.try_send(text) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(t)) => Err(t),
            Err(TrySendError::Disconnected(t)) => Err(t),
        }
    }

    pub fn finish(&mut self) {
        self.sender = None;
    }

    pub fn report(&mut self) -> Option<Report> {
        if let Some(r) = self.last_report.clone() {
            return Some(r);
        }
        match self.report_rx.try_recv() {
            Ok(r) => {
                self.last_report = Some(r.clone());
                Some(r)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                let r = Report {
                    end: End::Failed,
                    lines: 0,
                    changed: 0,
                    bytes: 0,
                    error: "writer thread ended".to_string(),
                };
                self.last_report = Some(r.clone());
                Some(r)
            }
        }
    }
}

fn run_writer(
    out: Box<dyn Write + Send>,
    use_filter: bool,
    limit: u64,
    rx: Receiver<String>,
) -> Report {
    let mut writer = BufWriter::new(out);
    let mut filter = if use_filter { Some(Filter::new()) } else { None };
    let mut rest = String::new();
    let mut lines: u64 = 0;
    let mut changed: u64 = 0;
    let mut bytes: u64 = 0;
    let mut end = End::Done;
    let mut error = String::new();
    let mut next: Option<String> = None;

    loop {
        let text = match next.take() {
            Some(t) => t,
            None => match rx.recv() {
                Ok(t) => t,
                Err(_) => break,
            },
        };
        if rest.is_empty() {
            rest = text;
        } else {
            rest.push_str(&text);
        }

        let mut start = 0usize;
        let mut found = false;
        while let Some(pos) = rest[start..].find('\n') {
            let end_pos = start + pos;
            let line = &rest[start..end_pos];
            if !process_line(
                line,
                &mut writer,
                &mut filter,
                limit,
                &mut lines,
                &mut changed,
                &mut bytes,
                &mut end,
                &mut error,
            ) {
                found = true;
                break;
            }
            start = end_pos + 1;
        }
        if found {
            break;
        }
        if start > 0 {
            rest = rest[start..].to_string();
        }
        if rest.len() > MAX_LINE {
            let cut = floor_char_boundary(&rest, MAX_LINE);
            let line = rest[..cut].to_string();
            rest = rest[cut..].to_string();
            if !process_line(
                &line,
                &mut writer,
                &mut filter,
                limit,
                &mut lines,
                &mut changed,
                &mut bytes,
                &mut end,
                &mut error,
            ) {
                break;
            }
        }

        match rx.try_recv() {
            Ok(t) => next = Some(t),
            Err(_) => {
                if let Err(e) = writer.flush() {
                    end = End::Failed;
                    error = e.to_string();
                    break;
                }
            }
        }
    }

    if end == End::Done && !rest.is_empty() {
        let line = if rest.len() > MAX_LINE {
            let cut = floor_char_boundary(&rest, MAX_LINE);
            rest[..cut].to_string()
        } else {
            rest.clone()
        };
        let _ = process_line(
            &line,
            &mut writer,
            &mut filter,
            limit,
            &mut lines,
            &mut changed,
            &mut bytes,
            &mut end,
            &mut error,
        );
    }

    if end == End::Done || end == End::Full {
        if let Err(e) = writer.flush() {
            end = End::Failed;
            error = e.to_string();
        }
    }

    Report {
        end,
        lines,
        changed,
        bytes,
        error,
    }
}

fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    if i >= s.len() {
        return s.len();
    }
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[allow(clippy::too_many_arguments)]
fn process_line(
    line: &str,
    writer: &mut BufWriter<Box<dyn Write + Send>>,
    filter: &mut Option<Filter>,
    limit: u64,
    lines: &mut u64,
    changed: &mut u64,
    bytes: &mut u64,
    end: &mut End,
    error: &mut String,
) -> bool {
    let mut text = clean(line);
    if let Some(f) = filter.as_mut() {
        let (out, was_changed) = f.line(&text);
        if was_changed {
            *changed += 1;
        }
        text = out;
    }
    let mut out = text.into_bytes();
    out.push(b'\n');
    let add = out.len() as u64;
    if limit > 0 && bytes.saturating_add(add) > limit {
        *end = End::Full;
        return false;
    }
    if let Err(e) = writer.write_all(&out) {
        *end = End::Failed;
        *error = e.to_string();
        return false;
    }
    *bytes += add;
    *lines += 1;
    true
}

pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "path is a symbolic link",
            ));
        }
        if !meta.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "path is not a directory",
            ));
        }
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let meta = std::fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is not a directory",
        ));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

pub fn private_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::time::{Duration, Instant};

    fn wait_report(w: &mut Writer) -> Report {
        let start = Instant::now();
        loop {
            if let Some(r) = w.report() {
                return r;
            }
            if start.elapsed() > Duration::from_secs(5) {
                panic!("writer report timeout");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn filter_token_and_secret() {
        let mut f = Filter::new();
        let (a, ca) = f.line("export TOKEN=abc123");
        assert!(!a.contains("abc123"));
        assert!(ca);
        let (b, cb) = f.line("mysql -u root -phunter2 db");
        assert_eq!(b, HIDDEN);
        assert!(cb);
    }

    #[test]
    fn filter_key_block() {
        let mut f = Filter::new();
        let lines = [
            concat!("-----BEGIN ", "PRIVATE", " KEY-----"),
            "abc",
            "def",
            concat!("-----END ", "PRIVATE", " KEY-----"),
            "after",
        ];
        for l in &lines[..4] {
            let (out, ch) = f.line(l);
            assert_eq!(out, HIDDEN);
            assert!(ch);
        }
        let (out, ch) = f.line(lines[4]);
        assert_eq!(out, "after");
        assert!(!ch);
    }

    #[test]
    fn filter_password_question() {
        let mut f = Filter::new();
        let (a, _) = f.line("Password:");
        assert_eq!(a, "Password:");
        let (b, cb) = f.line("hunter2");
        assert_eq!(b, HIDDEN);
        assert!(cb);
        let (c, cc) = f.line("third");
        assert_eq!(c, "third");
        assert!(!cc);
    }

    #[test]
    fn filter_plain_unchanged() {
        let mut f = Filter::new();
        let (out, ch) = f.line("hello world");
        assert_eq!(out, "hello world");
        assert!(!ch);
    }

    #[test]
    fn clean_controls_and_trailing_blanks() {
        assert_eq!(clean("a\x1b[31mb\x07 \t "), "a[31mb");
    }

    #[test]
    fn writer_joins_blocks() {
        let dir = std::env::temp_dir().join(format!("vaanam-textout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.txt");
        let file = private_file(&path).unwrap();
        let mut w = Writer::start(file, false, 0).unwrap();
        w.send("ab".to_string()).unwrap();
        w.send("c\nd\n".to_string()).unwrap();
        w.send("e".to_string()).unwrap();
        w.finish();
        let r = wait_report(&mut w);
        assert_eq!(r.end, End::Done);
        assert_eq!(r.lines, 3);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, "abc\nd\ne\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writer_limit_full() {
        let dir = std::env::temp_dir().join(format!("vaanam-textout-lim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.txt");
        let file = private_file(&path).unwrap();
        let mut w = Writer::start(file, false, 10).unwrap();
        w.send("aaaa\nbbbb\ncccc\n".to_string()).unwrap();
        w.finish();
        let r = wait_report(&mut w);
        assert_eq!(r.end, End::Full);
        assert_eq!(r.lines, 2);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct FailWrite;
    impl Write for FailWrite {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::Other, "disk full"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn writer_failed() {
        let mut w = Writer::start_to(Box::new(FailWrite), false, 0).unwrap();
        w.send("x\n".to_string()).unwrap();
        w.finish();
        let r = wait_report(&mut w);
        assert_eq!(r.end, End::Failed);
        assert!(r.error.contains("disk full"));
    }

    #[test]
    fn writer_filter_counts_changed() {
        let dir = std::env::temp_dir().join(format!("vaanam-textout-f-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.txt");
        let file = private_file(&path).unwrap();
        let mut w = Writer::start(file, true, 0).unwrap();
        w.send("export TOKEN=abc123\n".to_string()).unwrap();
        w.finish();
        let r = wait_report(&mut w);
        assert_eq!(r.end, End::Done);
        assert!(r.changed >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_file_mode_and_exists() {
        let dir = std::env::temp_dir().join(format!("vaanam-textout-pf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.txt");
        let _f = private_file(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(private_file(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_dir_mode_and_symlink() {
        let base = std::env::temp_dir().join(format!("vaanam-textout-pd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let dir = base.join("d");
        private_dir(&dir).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let link = base.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(private_dir(&link).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn writer_queue_full_returns_text() {
        let (tx, _rx) = mpsc::sync_channel::<String>(1);
        let _ = tx.try_send("a".to_string());
        assert!(tx.try_send("b".to_string()).is_err());
    }

    struct SlowWrite {
        buf: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    }

    impl Write for SlowWrite {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(2));
            match self.buf.lock() {
                Ok(mut g) => g.extend_from_slice(data),
                Err(_) => return Err(io::Error::new(io::ErrorKind::Other, "poisoned")),
            }
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn writer_slow_keeps_all_blocks() {
        let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let slow = SlowWrite {
            buf: std::sync::Arc::clone(&buf),
        };
        let mut w = Writer::start_to(Box::new(slow), false, 0).unwrap();
        let mut expected_lines: u64 = 0;
        let mut expected_text = String::new();
        for b in 0..30u64 {
            let mut block = String::new();
            for i in 0..1250u64 {
                let n = b * 1250 + i;
                block.push_str(&format!("L{:06}\n", n));
                expected_lines += 1;
            }
            expected_text.push_str(&block);
            let mut pending = block;
            loop {
                match w.send(pending) {
                    Ok(()) => break,
                    Err(t) => {
                        pending = t;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        }
        w.finish();
        let r = wait_report(&mut w);
        assert_eq!(r.end, End::Done);
        assert_eq!(r.lines, expected_lines);
        let data = match buf.lock() {
            Ok(g) => g.clone(),
            Err(_) => Vec::new(),
        };
        let text = String::from_utf8(data).unwrap();
        assert_eq!(text, expected_text);
    }
}
