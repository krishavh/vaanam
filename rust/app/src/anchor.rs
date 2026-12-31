//! Shells that live on when the window dies.
//!
//! A shell ends when the last handle of its terminal (the pty master) closes. So a tiny second
//! process, the anchor, keeps a copy of each handle. It is a fork of the window from before GTK
//! starts: no thread, no display, no network, and it reads nothing of what the shells print.
//!
//! - The window closes in the normal way: it says BYE, the anchor lets go, the shells end as always.
//! - The window dies (an error, `kill -9`, Force Quit): the anchor opens a private socket and
//!   waits. The next window takes the handles and shows the same shells, with their programs still
//!   running. After ten minutes without a window the anchor lets go and the shells end.
//!
//! When Linux runs out of memory, systemd ends the anchor with the window (one scope): then, and after a
//! restart, only the saved text comes back.
//!
//! The socket is in a folder that only this user can open. A machine that restarts loses the
//! shells as before; then the saved text comes back (session.json).

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long the shells wait for a new window.
const WAIT: Duration = Duration::from_secs(600);
const HOLD: u8 = b'H';
const DROP: u8 = b'D';
const BYE: u8 = b'B';
const END: u8 = b'E';
const TAKEN: u8 = b'T';

static LINK: OnceLock<Mutex<UnixStream>> = OnceLock::new();
static APART: AtomicBool = AtomicBool::new(false);

/// Keep the shells of a quick window apart from those of a normal window.
pub fn keep_apart() {
    APART.store(true, Ordering::SeqCst);
}

/// The folder beside `run` for the shells of a quick window: "/x/vaanam" -> "/x/vaanam-quick".
fn apart(run: &Path) -> PathBuf {
    match run.file_name() {
        Some(name) => run.with_file_name(format!("{}-quick", name.to_string_lossy())),
        None => run.join("quick"),
    }
}

fn shells_dir() -> PathBuf {
    let run = run_dir();
    if APART.load(Ordering::SeqCst) {
        apart(&run)
    } else {
        run
    }
}
static LINK_FD: AtomicI32 = AtomicI32::new(-1);

/// The 8 byte message that the signal handler writes: BYE, zeros.
const BYE_MSG: [u8; 8] = [BYE, 0, 0, 0, 0, 0, 0, 0];

pub(crate) fn run_dir() -> PathBuf {
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(d) if !d.is_empty() && std::env::var("VAANAM_ANCHOR_DIR").is_err() => PathBuf::from(d).join("vaanam"),
        _ => std::env::var("VAANAM_ANCHOR_DIR").map(PathBuf::from).unwrap_or_else(|_| crate::focus_data_dir().join("run")),
    }
}

/// One message: what, the pid of a shell, and for HOLD the handle beside it.
pub(crate) fn send(sock: &UnixStream, what: u8, pid: i32, fd: Option<RawFd>) -> std::io::Result<()> {
    let mut msg = [0u8; 8];
    msg[0] = what;
    msg[4..8].copy_from_slice(&pid.to_ne_bytes());
    let Some(fd) = fd else { return (&mut &*sock).write_all(&msg) };
    let mut iov = libc::iovec { iov_base: msg.as_mut_ptr().cast(), iov_len: msg.len() };
    let mut space = [0u64; 8]; // aligned room for one handle
    // SAFETY: all pointers are to locals that live during the call; the control buffer is larger
    // than CMSG_SPACE of one int, and the header is written with the CMSG macros of libc.
    unsafe {
        let mut hdr: libc::msghdr = std::mem::zeroed();
        hdr.msg_iov = &mut iov;
        hdr.msg_iovlen = 1;
        hdr.msg_control = space.as_mut_ptr().cast();
        hdr.msg_controllen = libc::CMSG_SPACE(4) as _;
        let c = libc::CMSG_FIRSTHDR(&hdr);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(4) as _;
        std::ptr::copy_nonoverlapping((&fd as *const RawFd).cast::<u8>(), libc::CMSG_DATA(c), 4);
        let n = libc::sendmsg(sock.as_raw_fd(), &hdr, 0);
        if n < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if (n as usize) < msg.len() {
            return (&mut &*sock).write_all(&msg[n as usize..]);
        }
    }
    Ok(())
}

/// The next message, or None when the other side is gone.
pub(crate) fn receive(sock: &UnixStream) -> Option<(u8, i32, Option<OwnedFd>)> {
    let mut msg = [0u8; 8];
    let mut got = 0usize;
    let mut handle: Option<OwnedFd> = None;
    while got < msg.len() {
        let mut iov = libc::iovec { iov_base: msg[got..].as_mut_ptr().cast(), iov_len: msg.len() - got };
        let mut space = [0u64; 8];
        // SAFETY: as in `send`; every handle that arrives becomes an OwnedFd exactly once.
        let n = unsafe {
            let mut hdr: libc::msghdr = std::mem::zeroed();
            hdr.msg_iov = &mut iov;
            hdr.msg_iovlen = 1;
            hdr.msg_control = space.as_mut_ptr().cast();
            hdr.msg_controllen = libc::CMSG_SPACE(4) as _;
            let n = libc::recvmsg(sock.as_raw_fd(), &mut hdr, 0);
            if n > 0 {
                let c = libc::CMSG_FIRSTHDR(&hdr);
                if !c.is_null() && (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                    let mut fd: RawFd = -1;
                    std::ptr::copy_nonoverlapping(libc::CMSG_DATA(c), (&mut fd as *mut RawFd).cast::<u8>(), 4);
                    if fd >= 0 {
                        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                        handle = Some(OwnedFd::from_raw_fd(fd));
                    }
                }
            }
            n
        };
        if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if n <= 0 {
            return None;
        }
        got += n as usize;
    }
    Some((msg[0], i32::from_ne_bytes([msg[4], msg[5], msg[6], msg[7]]), handle))
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks if the process is there.
    pid > 1 && unsafe { libc::kill(pid, 0) == 0 }
}

// ------------------------------------------------------------------ the anchor process

/// Keep the handles while the window lives. True = the window died and left shells behind.
fn keep(link: &UnixStream, held: &mut Vec<(i32, OwnedFd)>) -> bool {
    loop {
        match receive(link) {
            Some((HOLD, pid, Some(fd))) => {
                held.retain(|(p, _)| *p != pid);
                held.push((pid, fd));
            }
            Some((DROP, pid, _)) => held.retain(|(p, _)| *p != pid),
            Some((BYE, ..)) => return false,
            Some(_) => {}
            None => return held.iter().any(|(p, _)| alive(*p)),
        }
    }
}

/// Wait for a new window and give it the shells.
fn wait_for_window(dir: &Path, held: &mut Vec<(i32, OwnedFd)>, wait: Duration) {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let path = dir.join(format!("shells-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let Ok(door) = UnixListener::bind(&path) else { return };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let _ = door.set_nonblocking(true);
    let end = Instant::now() + wait;
    while Instant::now() < end {
        held.retain(|(p, _)| alive(*p));
        if held.is_empty() {
            break;
        }
        if let Ok((guest, _)) = door.accept() {
            let _ = guest.set_nonblocking(false);
            let _ = guest.set_read_timeout(Some(Duration::from_secs(10)));
            let sent = held.iter().all(|(p, fd)| send(&guest, HOLD, *p, Some(fd.as_raw_fd())).is_ok()) && send(&guest, END, 0, None).is_ok();
            // Let go only when the new window says that it has them.
            if sent && matches!(receive(&guest), Some((TAKEN, ..))) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let _ = std::fs::remove_file(&path);
}

/// Call once, before GTK and before any thread. False = no anchor; then all is as it was without one.
pub fn start() -> bool {
    let Ok((ours, theirs)) = UnixStream::pair() else { return false };
    // SAFETY: the process has one thread here; the child uses plain system calls and ends in _exit.
    match unsafe { libc::fork() } {
        -1 => false,
        0 => {
            drop(ours);
            unsafe {
                libc::setsid(); // Ctrl+C in the terminal that started the window is not for us
                let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
                for fd in 0..3 {
                    libc::dup2(null, fd);
                }
                let mine = theirs.as_raw_fd();
                for fd in 3..256 {
                    if fd != mine {
                        libc::close(fd);
                    }
                }
                libc::chdir(c"/".as_ptr());
            }
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut held = Vec::new();
                if keep(&theirs, &mut held) {
                    wait_for_window(&shells_dir(), &mut held, WAIT);
                }
            }));
            unsafe { libc::_exit(0) }
        }
        _ => {
            drop(theirs);
            let _ = ours.set_write_timeout(Some(Duration::from_millis(200)));
            LINK_FD.store(ours.as_raw_fd(), Ordering::SeqCst);
            // Every orderly end says BYE, also `Quit` in the Mac dock, which calls exit() without GTK.
            // SAFETY: a plain function without arguments; `bye` works at any time and does no harm twice.
            unsafe {
                libc::atexit(at_exit);
            }
            LINK.set(Mutex::new(ours)).is_ok()
        }
    }
}

// ------------------------------------------------------------------ signals during the start

/// SIGTERM, SIGINT and SIGHUP wait until `end_early`: call it right after `start`, before GTK.
/// A blocked signal is inherited by every program and thread that starts before `end_early`:
/// nothing may start a program between the two calls.
pub fn hold_signals() {
    // SAFETY: a plain sigset_t on the stack, filled and used by libc only.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::sigaddset(&mut set, libc::SIGHUP);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

extern "C" fn on_early_signal(_: libc::c_int) {
    // SAFETY: only async-signal-safe calls: write of a constant buffer, close, then _exit.
    // The handles are closed here because after _exit the driver's low-priority shader threads
    // can keep the process alive for seconds, and the shells would get their hang-up only then.
    unsafe {
        let fd = LINK_FD.load(Ordering::SeqCst);
        if fd >= 0 {
            libc::write(fd, BYE_MSG.as_ptr().cast(), BYE_MSG.len());
        }
        for fd in 3..1024 {
            libc::close(fd);
        }
        libc::_exit(0);
    }
}

extern "C" fn on_early_hang_up(_: libc::c_int) {}

/// From now on SIGTERM and SIGINT end the process at once: BYE to the anchor, then _exit(0).
/// SIGHUP does nothing. A signal that came since `hold_signals` acts now.
pub fn end_early() {
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: only reads the present action.
        let ignored = unsafe {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(sig, std::ptr::null(), &mut old) == 0 && old.sa_sigaction == libc::SIG_IGN
        };
        if ignored {
            continue;
        }
        // SAFETY: a plain function with one int argument; the struct is filled by libc.
        unsafe {
            let mut act: libc::sigaction = std::mem::zeroed();
            if sig == libc::SIGHUP {
                act.sa_sigaction = on_early_hang_up as *const () as usize;
                act.sa_flags = libc::SA_RESTART;
            } else {
                act.sa_sigaction = on_early_signal as *const () as usize;
            }
            libc::sigemptyset(&mut act.sa_mask);
            libc::sigaction(sig, &act, std::ptr::null_mut());
        }
    }
    // SAFETY: as in `hold_signals`.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGINT);
        libc::sigaddset(&mut set, libc::SIGHUP);
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
    }
}

// ------------------------------------------------------------------ the window side

extern "C" fn at_exit() {
    bye();
}

fn tell(what: u8, pid: i32, fd: Option<RawFd>) {
    if let Some(link) = LINK.get() {
        let link = link.lock().unwrap_or_else(|p| p.into_inner());
        // After the first BYE the anchor is gone: an error then says nothing.
        if let Err(e) = send(&link, what, pid, fd) {
            if what != BYE && what != DROP {
                eprintln!("vaanam-rs: anchor: {}", e);
            }
        }
    }
}

/// An anchor holds the shells of this window.
pub fn on() -> bool {
    LINK.get().is_some()
}

/// A shell started: keep its terminal alive.
pub fn hold(pid: i32, fd: BorrowedFd<'_>) {
    tell(HOLD, pid, Some(fd.as_raw_fd()));
}

/// A shell ended or its pane closed.
pub fn release(pid: i32) {
    if pid > 1 {
        tell(DROP, pid, None);
    }
}

/// The window closes in the normal way: let all shells go.
pub fn bye() {
    crate::logglue::bye();
    crate::pagerfile::clear_own(&crate::pagerfile::dir());
    crate::handoff::remove_own();
    tell(BYE, 0, None);
}

/// The shells that a dead window left behind.
pub fn recover() -> Vec<(i32, OwnedFd)> {
    recover_from(&shells_dir())
}

fn recover_from(dir: &Path) -> Vec<(i32, OwnedFd)> {
    let mut all = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return all };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("shells-") && name.ends_with(".sock")) {
            continue;
        }
        let sock = match UnixStream::connect(e.path()) {
            Ok(s) => s,
            Err(_) => {
                let _ = std::fs::remove_file(e.path()); // its anchor is gone
                continue;
            }
        };
        let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
        let mut some = Vec::new();
        let whole = loop {
            match receive(&sock) {
                Some((HOLD, pid, Some(fd))) => some.push((pid, fd)),
                Some((END, ..)) => break true,
                _ => break false,
            }
        };
        if whole && send(&sock, TAKEN, 0, None).is_ok() {
            all.extend(some.into_iter().filter(|(p, _)| alive(*p)));
            let _ = (&sock).read(&mut [0u8; 1]); // until the anchor let go
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("vaanam-anchor-{}-{}", tag, std::process::id()))
    }

    #[test]
    fn apart_names() {
        assert_eq!(apart(Path::new("/x/vaanam")), PathBuf::from("/x/vaanam-quick"));
        assert_eq!(apart(Path::new("/tmp/r")), PathBuf::from("/tmp/r-quick"));
    }

    #[test]
    fn a_message_carries_a_handle() {
        let (a, b) = UnixStream::pair().unwrap();
        let (mut r, w) = std::io::pipe().unwrap();
        send(&a, HOLD, 42, Some(w.as_raw_fd())).unwrap();
        send(&a, DROP, 43, None).unwrap();
        drop(w);
        let (what, pid, fd) = receive(&b).unwrap();
        assert_eq!((what, pid), (HOLD, 42));
        std::fs::File::from(fd.unwrap()).write_all(b"hi").unwrap();
        let mut s = String::new();
        r.read_to_string(&mut s).unwrap();
        assert_eq!(s, "hi");
        assert!(matches!(receive(&b), Some((DROP, 43, None))));
        drop(a);
        assert!(receive(&b).is_none());
    }

    #[test]
    fn the_signal_message_is_a_bye() {
        let (a, b) = UnixStream::pair().unwrap();
        (&a).write_all(&BYE_MSG).unwrap();
        assert!(matches!(receive(&b), Some((BYE, 0, None))));
    }

    #[test]
    fn a_normal_close_keeps_nothing() {
        let (a, b) = UnixStream::pair().unwrap();
        let f = std::fs::File::open("/dev/null").unwrap();
        send(&a, HOLD, std::process::id() as i32, Some(f.as_raw_fd())).unwrap();
        send(&a, BYE, 0, None).unwrap();
        assert!(!keep(&b, &mut Vec::new()));
    }

    #[test]
    fn a_new_window_takes_the_shells_of_a_dead_one() {
        let d = dir("take");
        let mut child = Command::new("sleep").arg("30").stdin(Stdio::null()).spawn().unwrap();
        let pid = child.id() as i32;
        let (a, b) = UnixStream::pair().unwrap();
        let f = std::fs::File::open("/dev/null").unwrap();
        send(&a, HOLD, pid, Some(f.as_raw_fd())).unwrap();
        send(&a, HOLD, 999_999_99, Some(f.as_raw_fd())).unwrap(); // gone by now
        drop(a); // the window dies
        let d2 = d.clone();
        let anchor = std::thread::spawn(move || {
            let mut held = Vec::new();
            assert!(keep(&b, &mut held));
            wait_for_window(&d2, &mut held, Duration::from_secs(20));
        });
        let mut got = Vec::new();
        for _ in 0..100 {
            got = recover_from(&d);
            if !got.is_empty() { break; }
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(got.iter().map(|(p, _)| *p).collect::<Vec<_>>(), vec![pid]);
        anchor.join().unwrap();
        assert!(recover_from(&d).is_empty(), "only one window gets them");
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn nobody_comes_and_the_anchor_goes() {
        let d = dir("alone");
        let f = std::fs::File::open("/dev/null").unwrap();
        let mut held = vec![(std::process::id() as i32, OwnedFd::from(f))];
        wait_for_window(&d, &mut held, Duration::from_millis(200));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "no socket stays");
        let _ = std::fs::remove_dir_all(&d);
    }
}
