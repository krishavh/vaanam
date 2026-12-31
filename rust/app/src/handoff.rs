//! Hand a living tab from one Vaanam window to another.
//!
//! Each window listens on `<run folder>-windows/window-<pid>.sock`. A second window connects, asks for a tab
//! (or for the window state), and receives the terminal handles over the socket, so the programs
//! keep running. No GTK types live here: only std, libc and the anchor's message helpers.

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::anchor;
use crate::ctlsock;

const ASK_TAB: u8 = b'A';
const ASK_STATE: u8 = b'S';
const COME: u8 = b'C';
const GIVE: u8 = b'G';
const END: u8 = b'E';
const TAKEN: u8 = b'T';
const QUICK: u8 = b'Q';
const HEARD: u8 = b'H';

/// Largest text frame we accept or send.
const MAX_TEXT: usize = 8 * 1024 * 1024;

/// The folder next to `run` for the window sockets: "/x/vaanam" -> "/x/vaanam-windows".
fn beside(run: &Path) -> PathBuf {
    match run.file_name() {
        Some(name) => run.with_file_name(format!("{}-windows", name.to_string_lossy())),
        None => run.join("windows"),
    }
}

fn windows_dir() -> PathBuf {
    beside(&anchor::run_dir())
}

/// Remove a socket file and, when it is empty, its folder.
fn clear(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

/// Remove the socket file of this window. For the ways out that run no Drop.
pub fn remove_own() {
    clear(&windows_dir().join(format!("window-{}.sock", std::process::id())));
}

/// One question from another window.
pub enum Question {
    Tab(usize),
    State,
    Come { from: i32, tab: usize },
    Quick { show_only: bool },
}

/// The listener of this window. Dropping it removes the socket file.
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
}

impl Server {
    /// Listen on the standard windows folder for this process.
    pub fn open() -> Option<Server> {
        Server::open_in(&windows_dir(), std::process::id() as i32)
    }

    /// Listen on `dir/window-<pid>.sock`.
    pub fn open_in(dir: &Path, pid: i32) -> Option<Server> {
        let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
        let meta = std::fs::metadata(dir).ok()?;
        if !meta.is_dir() {
            return None;
        }
        // SAFETY: getuid has no arguments and cannot fail.
        if meta.uid() != unsafe { libc::getuid() } {
            return None;
        }
        if meta.mode() & 0o077 != 0 {
            if std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).is_err() {
                return None;
            }
        }
        let path = dir.join(format!("window-{}.sock", pid));
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("vaanam-rs: handoff: cannot bind {}: {}", path.display(), e);
                return None;
            }
        };
        if std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).is_err() {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        if listener.set_nonblocking(true).is_err() {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        Some(Server { listener, path })
    }

    /// The raw descriptor of the listener, for a watch on it.
    pub fn fd(&self) -> std::os::fd::RawFd {
        self.listener.as_raw_fd()
    }

    /// At most one waiting connection. None at once when nobody asks.
    pub fn poll(&self) -> Option<(Question, UnixStream)> {
        let (stream, _) = match self.listener.accept() {
            Ok(v) => v,
            Err(_) => return None,
        };
        let peer = ctlsock::peer(&stream)?;
        if !ctlsock::trusted(peer) {
            return None;
        }
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
        let (what, num, _fd) = anchor::receive(&stream)?;
        let question = match what {
            ASK_TAB => Question::Tab(num.max(0) as usize),
            ASK_STATE => Question::State,
            COME => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let text = read_text(&stream)?;
                let from = text.trim().parse::<i32>().ok()?;
                Question::Come { from, tab: num.max(0) as usize }
            }
            QUICK => Question::Quick { show_only: num == 1 },
            _ => return None,
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        Some((question, stream))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        clear(&self.path);
    }
}

/// Write one text frame: 4 bytes little endian length, then UTF-8.
fn write_text(sock: &UnixStream, text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() > MAX_TEXT {
        return false;
    }
    let mut s = sock;
    if s.write_all(&(bytes.len() as u32).to_le_bytes()).is_err() {
        return false;
    }
    s.write_all(bytes).is_ok()
}

/// Read one text frame. A length over 8 MB is refused.
fn read_text(sock: &UnixStream) -> Option<String> {
    let mut s = sock;
    let mut len = [0u8; 4];
    s.read_exact(&mut len).ok()?;
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_TEXT {
        return None;
    }
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

/// Send a tab: text frame, one GIVE per shell, END, then wait for TAKEN.
pub fn give_tab(s: &UnixStream, text: &str, shells: &[(i32, BorrowedFd<'_>)]) -> bool {
    if !write_text(s, text) {
        return false;
    }
    for (pid, fd) in shells {
        if anchor::send(s, GIVE, *pid, Some(fd.as_raw_fd())).is_err() {
            return false;
        }
    }
    if anchor::send(s, END, 0, None).is_err() {
        return false;
    }
    matches!(anchor::receive(s), Some((TAKEN, ..)))
}

/// Send the window state text.
pub fn give_state(s: &UnixStream, text: &str) -> bool {
    write_text(s, text)
}

/// Tell the asker that the quick window did the work.
pub fn heard(s: &UnixStream) -> bool {
    anchor::send(s, HEARD, 0, None).is_ok()
}

/// Pull a tab out of the window `from`.
pub fn take_tab(from: i32, tab: usize) -> Option<(String, Vec<(i32, OwnedFd)>)> {
    take_tab_in(&windows_dir(), from, tab)
}

/// Pull a tab out of the window `from`, looking in `dir`.
pub fn take_tab_in(dir: &Path, from: i32, tab: usize) -> Option<(String, Vec<(i32, OwnedFd)>)> {
    let path = dir.join(format!("window-{}.sock", from));
    let sock = UnixStream::connect(&path).ok()?;
    let peer = ctlsock::peer(&sock)?;
    if !ctlsock::trusted(peer) {
        return None;
    }
    let _ = sock.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(4)));
    let tab_i = i32::try_from(tab).ok()?;
    anchor::send(&sock, ASK_TAB, tab_i, None).ok()?;
    let text = read_text(&sock)?;
    let mut shells = Vec::new();
    loop {
        match anchor::receive(&sock) {
            Some((GIVE, pid, Some(fd))) => shells.push((pid, fd)),
            Some((END, ..)) => break,
            Some((GIVE, _, None)) => return None,
            Some(_) => {}
            None => return None,
        }
    }
    anchor::send(&sock, TAKEN, 0, None).ok()?;
    Some((text, shells))
}

/// Ask a window for its state text.
pub fn ask_state(pid: i32) -> Option<String> {
    ask_state_in(&windows_dir(), pid)
}

/// Ask a window in `dir` for its state text.
pub fn ask_state_in(dir: &Path, pid: i32) -> Option<String> {
    let path = dir.join(format!("window-{}.sock", pid));
    let sock = UnixStream::connect(&path).ok()?;
    let peer = ctlsock::peer(&sock)?;
    if !ctlsock::trusted(peer) {
        return None;
    }
    let _ = sock.set_read_timeout(Some(Duration::from_secs(4)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(4)));
    anchor::send(&sock, ASK_STATE, 0, None).ok()?;
    read_text(&sock)
}

/// Tell a window to pull tab `tab` from us.
pub fn ask_come(to: i32, tab: usize) -> bool {
    ask_come_in(&windows_dir(), to, std::process::id() as i32, tab)
}

/// Ask a quick window to show or hide itself.
pub fn ask_quick(to: i32, show_only: bool) -> bool {
    ask_quick_in(&windows_dir(), to, show_only)
}

/// Ask a quick window in `dir` to show or hide itself.
pub fn ask_quick_in(dir: &Path, to: i32, show_only: bool) -> bool {
    let path = dir.join(format!("window-{}.sock", to));
    let Ok(sock) = UnixStream::connect(&path) else { return false };
    let Some(peer) = ctlsock::peer(&sock) else { return false };
    if !ctlsock::trusted(peer) {
        return false;
    }
    let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(3)));
    let num = if show_only { 1 } else { 0 };
    if anchor::send(&sock, QUICK, num, None).is_err() {
        return false;
    }
    matches!(anchor::receive(&sock), Some((HEARD, ..)))
}

/// Tell a window in `dir` to pull tab `tab` from `from`.
pub fn ask_come_in(dir: &Path, to: i32, from: i32, tab: usize) -> bool {
    let path = dir.join(format!("window-{}.sock", to));
    let Ok(sock) = UnixStream::connect(&path) else { return false };
    let Some(peer) = ctlsock::peer(&sock) else { return false };
    if !ctlsock::trusted(peer) {
        return false;
    }
    let _ = sock.set_write_timeout(Some(Duration::from_secs(4)));
    let Ok(tab_i) = i32::try_from(tab) else { return false };
    if anchor::send(&sock, COME, tab_i, None).is_err() {
        return false;
    }
    write_text(&sock, &from.to_string())
}

/// Pids of the other living windows.
pub fn others() -> Vec<i32> {
    others_in(&windows_dir(), std::process::id() as i32)
}

/// Pids of the other living windows in `dir`, sorted. Dead sockets are removed.
pub fn others_in(dir: &Path, own: i32) -> Vec<i32> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("window-") else { continue };
        let Some(num) = rest.strip_suffix(".sock") else { continue };
        let Ok(pid) = num.parse::<i32>() else { continue };
        if pid <= 0 || pid == own {
            continue;
        }
        match UnixStream::connect(e.path()) {
            Ok(s) => {
                drop(s);
                out.push(pid);
            }
            Err(err) if err.kind() == std::io::ErrorKind::ConnectionRefused => {
                let _ = std::fs::remove_file(e.path());
            }
            Err(_) => {}
        }
    }
    out.sort_unstable();
    out
}

/// The text put on a drag: "vaanam-tab:<tab>:<own pid>".
pub fn drag_text(tab: usize) -> String {
    format!("vaanam-tab:{}:{}", tab, std::process::id())
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Read "vaanam-tab:7" (pid 0 = this window) or "vaanam-tab:7:1234".
pub fn parse_drag(text: &str) -> Option<(usize, i32)> {
    let mut parts = text.split(':');
    if parts.next()? != "vaanam-tab" {
        return None;
    }
    let tab_s = parts.next()?;
    if !digits(tab_s) {
        return None;
    }
    let tab = tab_s.parse::<usize>().ok()?;
    let pid = match parts.next() {
        None => 0,
        Some(p) => {
            if !digits(p) {
                return None;
            }
            p.parse::<i32>().ok()?
        }
    };
    if parts.next().is_some() {
        return None;
    }
    Some((tab, pid))
}

/// Read the value of --take: "1234:7" = window pid 1234, tab 7.
pub fn parse_take(text: &str) -> Option<(i32, usize)> {
    let mut parts = text.split(':');
    let pid_s = parts.next()?;
    let tab_s = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if !digits(pid_s) || !digits(tab_s) {
        return None;
    }
    let pid = pid_s.parse::<i32>().ok()?;
    if pid <= 0 {
        return None;
    }
    let tab = tab_s.parse::<usize>().ok()?;
    Some((pid, tab))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsFd, FromRawFd, RawFd};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vh-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn pipe() -> (OwnedFd, OwnedFd) {
        let mut fds = [0 as RawFd; 2];
        // SAFETY: fds points to two valid ints.
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        // SAFETY: both are fresh handles owned by us.
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    #[test]
    fn beside_names() {
        assert_eq!(beside(Path::new("/x/vaanam")), PathBuf::from("/x/vaanam-windows"));
        assert_eq!(beside(Path::new("/tmp/r")), PathBuf::from("/tmp/r-windows"));
    }

    #[test]
    fn a_server_removes_its_folder() {
        let d = dir("clear");
        let sub = d.join("w");
        {
            let s = Server::open_in(&sub, 4246).expect("server");
            drop(s);
        }
        assert!(!sub.exists(), "empty folder stays");
        let sub2 = d.join("w2");
        {
            let s = Server::open_in(&sub2, 4247).expect("server");
            let _ = std::fs::write(sub2.join("other"), b"x");
            drop(s);
        }
        assert!(sub2.exists(), "folder with a file was removed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn drag_and_take_texts() {
        let own = std::process::id() as i32;
        assert_eq!(drag_text(7), format!("vaanam-tab:7:{}", own));
        assert_eq!(parse_drag("vaanam-tab:7"), Some((7, 0)));
        assert_eq!(parse_drag("vaanam-tab:7:1234"), Some((7, 1234)));
        assert_eq!(parse_drag("vaanam-tab:x"), None);
        assert_eq!(parse_drag("vaanam-tab:1:-5"), None);
        assert_eq!(parse_drag(""), None);
        assert_eq!(parse_drag("vaanam-tab:"), None);
        assert_eq!(parse_drag("vaanam-tab:1:2:3"), None);
        assert_eq!(parse_drag("vaanam-tab:1:"), None);
        assert_eq!(parse_take("1234:7"), Some((1234, 7)));
        assert_eq!(parse_take("1234"), None);
        assert_eq!(parse_take("1234:x"), None);
        assert_eq!(parse_take("-1:7"), None);
        assert_eq!(parse_take("0:7"), None);
        assert_eq!(parse_take(""), None);
        assert_eq!(parse_take("1234:7:8"), None);
    }

    #[test]
    fn a_tab_goes_over_with_its_handles() {
        let d = dir("tab");
        let server = Server::open_in(&d, 4242).expect("server");
        let (r1, w1) = pipe();
        let (r2, w2) = pipe();
        let srv = thread::spawn(move || {
            let mut done = false;
            for _ in 0..600 {
                if let Some((q, stream)) = server.poll() {
                    if let Question::Tab(tab) = q {
                        assert_eq!(tab, 7);
                        let shells = [(1001, r1.as_fd()), (1002, r2.as_fd())];
                        assert!(give_tab(&stream, "hello", &shells));
                        done = true;
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            assert!(done, "server never saw the question");
        });
        let mut got = None;
        for _ in 0..600 {
            if let Some(v) = take_tab_in(&d, 4242, 7) {
                got = Some(v);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let (text, shells) = got.expect("take");
        assert_eq!(text, "hello");
        assert_eq!(shells.len(), 2);
        assert_eq!(shells[0].0, 1001);
        assert_eq!(shells[1].0, 1002);
        let mut w1 = std::fs::File::from(w1);
        let mut w2 = std::fs::File::from(w2);
        w1.write_all(b"x").unwrap();
        w2.write_all(b"y").unwrap();
        let mut it = shells.into_iter();
        let (_, h1) = it.next().expect("first");
        let (_, h2) = it.next().expect("second");
        let mut f1 = std::fs::File::from(h1);
        let mut f2 = std::fs::File::from(h2);
        let mut b1 = [0u8; 1];
        let mut b2 = [0u8; 1];
        f1.read_exact(&mut b1).unwrap();
        f2.read_exact(&mut b2).unwrap();
        assert_eq!(&b1, b"x");
        assert_eq!(&b2, b"y");
        srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_tab_gives_none() {
        let d = dir("miss");
        let server = Server::open_in(&d, 4243).expect("server");
        let seen = Arc::new(AtomicBool::new(false));
        let seen2 = seen.clone();
        let srv = thread::spawn(move || {
            for _ in 0..600 {
                if let Some((q, stream)) = server.poll() {
                    if let Question::Tab(_) = q {
                        seen2.store(true, Ordering::SeqCst);
                        drop(stream);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let got = take_tab_in(&d, 4243, 99);
        assert!(got.is_none());
        srv.join().unwrap();
        assert!(seen.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn state_text_with_tamil_letters() {
        let d = dir("state");
        let server = Server::open_in(&d, 4244).expect("server");
        let srv = thread::spawn(move || {
            for _ in 0..600 {
                if let Some((q, stream)) = server.poll() {
                    if let Question::State = q {
                        assert!(give_state(&stream, "வணக்கம்"));
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let mut got = None;
        for _ in 0..600 {
            if let Some(s) = ask_state_in(&d, 4244) {
                got = Some(s);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(got.as_deref(), Some("வணக்கம்"));
        srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn come_carries_pid_and_tab() {
        let d = dir("come");
        let server = Server::open_in(&d, 4245).expect("server");
        let seen = Arc::new(AtomicBool::new(false));
        let seen2 = seen.clone();
        let srv = thread::spawn(move || {
            for _ in 0..600 {
                if let Some((q, _stream)) = server.poll() {
                    if let Question::Come { from, tab } = q {
                        assert_eq!((from, tab), (1234, 7));
                        seen2.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let mut ok = false;
        for _ in 0..600 {
            if ask_come_in(&d, 4245, 1234, 7) {
                ok = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(ok);
        srv.join().unwrap();
        assert!(seen.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn others_skips_us_and_removes_dead_sockets() {
        let d = dir("others");
        let own = std::process::id() as i32;
        let _s1 = Server::open_in(&d, own).expect("own");
        let _s2 = Server::open_in(&d, 5555).expect("live");
        let dead = d.join("window-9999.sock");
        {
            let _l = UnixListener::bind(&dead).expect("dead bind");
        }
        assert!(dead.exists());
        let list = others_in(&d, own);
        assert_eq!(list, vec![5555]);
        assert!(!dead.exists(), "dead socket file stays");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn quick_show_and_hide() {
        let d = dir("quick");
        let server = Server::open_in(&d, 4248).expect("server");
        let srv = thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..600 {
                if let Some((q, stream)) = server.poll() {
                    if let Question::Quick { show_only } = q {
                        seen.push(show_only);
                        assert!(heard(&stream));
                        if seen.len() == 2 {
                            break;
                        }
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(seen, vec![true, false]);
        });
        let mut ok = false;
        for _ in 0..600 {
            if ask_quick_in(&d, 4248, true) {
                ok = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(ok);
        let mut ok2 = false;
        for _ in 0..600 {
            if ask_quick_in(&d, 4248, false) {
                ok2 = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(ok2);
        srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn quick_without_heard_is_false() {
        let d = dir("quick-no");
        let server = Server::open_in(&d, 4249).expect("server");
        let srv = thread::spawn(move || {
            for _ in 0..600 {
                if let Some((q, stream)) = server.poll() {
                    if let Question::Quick { .. } = q {
                        drop(stream);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        assert!(!ask_quick_in(&d, 4249, true));
        srv.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn quick_no_socket_is_false() {
        let d = dir("quick-none");
        assert!(!ask_quick_in(&d, 12345, true));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wrong_frame_length_is_refused() {
        let (a, b) = UnixStream::pair().unwrap();
        let mut w = &a;
        w.write_all(&((MAX_TEXT as u32) + 1).to_le_bytes()).unwrap();
        assert!(read_text(&b).is_none());
        let (a2, b2) = UnixStream::pair().unwrap();
        let mut w2 = &a2;
        w2.write_all(&10u32.to_le_bytes()).unwrap();
        w2.write_all(b"abc").unwrap();
        drop(a2);
        assert!(read_text(&b2).is_none());
    }
}
