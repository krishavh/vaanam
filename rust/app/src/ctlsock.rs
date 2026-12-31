use std::ffi::c_void;
use std::fs::{self, DirBuilder, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ctlproto::{self, Refusal};

const MAX_ANSWER: usize = 64 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 16;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const ANSWER_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const STRANGER_LOG_INTERVAL: Duration = Duration::from_secs(10);

static OWN_PATH: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static ATEXIT: OnceLock<()> = OnceLock::new();

fn linux() -> bool {
    Path::new("/proc/self/stat").exists()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Peer {
    pub pid: i32,
    pub uid: u32,
}

/// The other side of a connection. None = cannot say.
pub fn peer(s: &UnixStream) -> Option<Peer> {
    let fd = s.as_raw_fd();
    if linux() {
        let mut cred = [0i32; 3];
        let mut len = std::mem::size_of::<[i32; 3]>() as libc::socklen_t;
        let r = unsafe {
            libc::getsockopt(
                fd,
                1, // SOL_SOCKET
                17, // SO_PEERCRED
                cred.as_mut_ptr() as *mut c_void,
                &mut len,
            )
        };
        if r != 0 || len as usize != std::mem::size_of::<[i32; 3]>() {
            return None;
        }
        Some(Peer {
            pid: cred[0],
            uid: cred[1] as u32,
        })
    } else {
        type GetPeerEid =
            unsafe extern "C" fn(libc::c_int, *mut libc::uid_t, *mut libc::gid_t) -> libc::c_int;
        let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"getpeereid".as_ptr()) };
        if sym.is_null() {
            return None;
        }
        let f: GetPeerEid = unsafe { std::mem::transmute::<*mut c_void, GetPeerEid>(sym) };
        let mut uid: libc::uid_t = 0;
        let mut gid: libc::gid_t = 0;
        let r = unsafe { f(fd, &mut uid, &mut gid) };
        if r != 0 {
            return None;
        }
        let mut pid: i32 = 0;
        let mut len = std::mem::size_of::<i32>() as libc::socklen_t;
        let r = unsafe {
            libc::getsockopt(
                fd,
                0, // SOL_LOCAL
                2, // LOCAL_PEERPID
                &mut pid as *mut i32 as *mut c_void,
                &mut len,
            )
        };
        if r != 0 || len as usize != std::mem::size_of::<i32>() {
            return None;
        }
        Some(Peer {
            pid,
            uid: uid as u32,
        })
    }
}

/// Same user, a real pid, and on Linux the same pid and user namespace as this process.
pub fn trusted(p: Peer) -> bool {
    if p.pid <= 0 {
        return false;
    }
    let uid = unsafe { libc::getuid() };
    if p.uid != uid {
        return false;
    }
    if linux() {
        let a = fs::read_link(format!("/proc/{}/ns/pid", p.pid));
        let b = fs::read_link("/proc/self/ns/pid");
        let c = fs::read_link(format!("/proc/{}/ns/user", p.pid));
        let d = fs::read_link("/proc/self/ns/user");
        match (a, b, c, d) {
            (Ok(a), Ok(b), Ok(c), Ok(d)) => a == b && c == d,
            _ => false,
        }
    } else {
        true
    }
}

pub fn dir() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_CTL_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("XDG_RUNTIME_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v).join("vaanam-ctl");
        }
    }
    crate::focus_data_dir().join("ctl")
}

pub struct Answer {
    tx: mpsc::Sender<String>,
    gone: Arc<AtomicBool>,
}

impl Answer {
    pub fn send(&self, line: String) {
        let _ = self.tx.send(line);
    }

    pub fn gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }
}

pub struct Asked {
    pub line: String,
    pub peer: Peer,
    pub answer: Answer,
}

type OnAsk = Arc<dyn Fn(Asked) + Send + Sync>;

pub struct Server {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    listener: UnixListener,
    handle: Option<thread::JoinHandle<()>>,
}

impl Server {
    pub fn open(on_ask: impl Fn(Asked) + Send + Sync + 'static) -> io::Result<Server> {
        let pid = std::process::id() as i32;
        let server = Server::open_in(&dir(), pid, on_ask)?;
        let path = server.path.clone();
        let m = OWN_PATH.get_or_init(|| Mutex::new(None));
        match m.lock() {
            Ok(mut g) => *g = Some(path),
            Err(p) => *p.into_inner() = Some(path),
        }
        if ATEXIT.set(()).is_ok() {
            unsafe {
                libc::atexit(atexit_fn);
            }
        }
        Ok(server)
    }

    pub fn open_in(
        dir: &Path,
        pid: i32,
        on_ask: impl Fn(Asked) + Send + Sync + 'static,
    ) -> io::Result<Server> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        check_dir(dir)?;

        let path = dir.join(format!("window-{}.sock", pid));
        if path.as_os_str().as_bytes().len() > 100 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path of the socket is too long",
            ));
        }

        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }

        let listener = UnixListener::bind(&path)?;
        if let Err(e) = fs::set_permissions(&path, Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        let listener2 = match listener.try_clone() {
            Ok(l) => l,
            Err(e) => {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        };

        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let on_ask: OnAsk = Arc::new(on_ask);
        let handle = match thread::Builder::new()
            .name("vaanam-ctl".into())
            .spawn(move || accept_loop(listener, stop2, on_ask))
        {
            Ok(h) => h,
            Err(e) => {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        };

        Ok(Server {
            path,
            stop,
            listener: listener2,
            handle: Some(handle),
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let fd = self.listener.as_raw_fd();
        unsafe {
            libc::shutdown(fd, libc::SHUT_RDWR);
        }
        let _ = UnixStream::connect(&self.path);
        let _ = fs::remove_file(&self.path);
        self.handle.take();
        clear_own_if(&self.path);
    }
}

fn check_dir(dir: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the socket folder is not a real folder",
        ));
    }
    let uid = unsafe { libc::getuid() };
    if meta.uid() != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the socket folder belongs to somebody else",
        ));
    }
    if (meta.mode() & 0o777) != 0o700 {
        fs::set_permissions(dir, Permissions::from_mode(0o700))?;
        let meta = fs::symlink_metadata(dir)?;
        if !meta.file_type().is_dir() || meta.uid() != uid || (meta.mode() & 0o777) != 0o700 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the socket folder has wrong rights",
            ));
        }
    }
    Ok(())
}

extern "C" fn atexit_fn() {
    remove_own();
}

/// Remove the socket file of this process. Also called at exit().
pub fn remove_own() {
    if let Some(m) = OWN_PATH.get() {
        if let Ok(mut g) = m.try_lock() {
            if let Some(p) = g.take() {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn clear_own_if(path: &Path) {
    if let Some(m) = OWN_PATH.get() {
        if let Ok(mut g) = m.try_lock() {
            if g.as_deref() == Some(path) {
                *g = None;
            }
        }
    }
}

fn accept_loop(listener: UnixListener, stop: Arc<AtomicBool>, on_ask: OnAsk) {
    let active = Arc::new(AtomicUsize::new(0));
    let mut last_stranger: Option<Instant> = None;

    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let p = match peer(&stream) {
                    Some(p) => p,
                    None => continue,
                };
                if !trusted(p) {
                    let now = Instant::now();
                    let log = match last_stranger {
                        Some(t) => now.duration_since(t) >= STRANGER_LOG_INTERVAL,
                        None => true,
                    };
                    if log {
                        eprintln!("vaanam-ctl: refused a caller from another user or namespace");
                        last_stranger = Some(now);
                    }
                    continue;
                }

                let n = active.fetch_add(1, Ordering::SeqCst);
                if n >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::SeqCst);
                    let mut stream = stream;
                    let line = ctlproto::no(&ctlproto::refuse("busy", "too many callers"));
                    write_answer(&mut stream, &line);
                    continue;
                }

                let active2 = active.clone();
                let on_ask2 = on_ask.clone();
                let mut stream = stream;
                let spawned = thread::Builder::new()
                    .name("vaanam-ctl-conn".into())
                    .spawn(move || {
                        let _guard = ActiveGuard(active2);
                        handle_conn(&mut stream, p, on_ask2);
                    });
                if spawned.is_err() {
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(_) => {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

struct ActiveGuard(Arc<AtomicUsize>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

enum ReadErr {
    Usage(&'static str),
    Timeout,
    Io,
}

fn read_request(stream: &mut UnixStream) -> Result<String, ReadErr> {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let mut buf = Vec::new();
    let mut block = [0u8; 16 * 1024];

    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(ReadErr::Timeout);
        }
        let rem = deadline - now;
        stream
            .set_read_timeout(Some(rem))
            .map_err(|_| ReadErr::Io)?;
        match stream.read(&mut block) {
            Ok(0) => return Err(ReadErr::Usage("request has no newline")),
            Ok(n) => {
                let chunk = &block[..n];
                if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                    buf.extend_from_slice(&chunk[..pos]);
                    if buf.len() > ctlproto::MAX_REQUEST {
                        return Err(ReadErr::Usage("request too long"));
                    }
                    break;
                }
                buf.extend_from_slice(chunk);
                if buf.len() > ctlproto::MAX_REQUEST {
                    return Err(ReadErr::Usage("request too long"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.kind() == io::ErrorKind::TimedOut =>
            {
                return Err(ReadErr::Timeout);
            }
            Err(_) => return Err(ReadErr::Io),
        }
    }

    String::from_utf8(buf).map_err(|_| ReadErr::Usage("request is not UTF-8"))
}

fn handle_conn(stream: &mut UnixStream, p: Peer, on_ask: OnAsk) {
    let line = match read_request(stream) {
        Ok(line) => line,
        Err(ReadErr::Usage(msg)) => {
            let line = ctlproto::no(&ctlproto::refuse("usage", msg));
            write_answer(stream, &line);
            return;
        }
        Err(ReadErr::Timeout) => {
            let line = ctlproto::no(&ctlproto::refuse("usage", "request timed out"));
            write_answer(stream, &line);
            return;
        }
        Err(ReadErr::Io) => return,
    };

    let (tx, rx) = mpsc::channel::<String>();
    let gone = Arc::new(AtomicBool::new(false));
    let answer = Answer {
        tx,
        gone: gone.clone(),
    };
    on_ask(Asked {
        line,
        peer: p,
        answer,
    });

    let answer_line = loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => break line,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if caller_hung_up(stream) {
                    gone.store(true, Ordering::SeqCst);
                    return;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break ctlproto::no(&ctlproto::refuse("error", "the window gave no answer"));
            }
        }
    };

    write_answer(stream, &answer_line);
}

fn caller_hung_up(stream: &UnixStream) -> bool {
    let fd = stream.as_raw_fd();
    let mut b = [0u8; 1];
    let n = unsafe {
        libc::recv(
            fd,
            b.as_mut_ptr() as *mut c_void,
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    n == 0
}

fn write_answer(stream: &mut UnixStream, line: &str) {
    let _ = stream.set_write_timeout(Some(ANSWER_WRITE_TIMEOUT));
    let _ = stream.write_all(line.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

/// Pids of the windows that listen in `dir`, sorted. A dead socket file is removed.
pub fn windows_in(dir: &Path) -> Vec<i32> {
    let mut pids = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return pids,
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(mid) = name
            .strip_prefix("window-")
            .and_then(|s| s.strip_suffix(".sock"))
        else {
            continue;
        };
        let Ok(pid) = mid.parse::<i32>() else {
            continue;
        };
        if pid <= 0 {
            continue;
        }
        let path = entry.path();
        match UnixStream::connect(&path) {
            Ok(_) => pids.push(pid),
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                let _ = fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// The client side: one request, one answer. `limit` None = wait without end.
pub fn ask(
    dir: &Path,
    pid: i32,
    line: &str,
    limit: Option<Duration>,
) -> Result<Value, Refusal> {
    let path = dir.join(format!("window-{}.sock", pid));
    let mut stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(e)
            if e.kind() == io::ErrorKind::NotFound
                || e.kind() == io::ErrorKind::ConnectionRefused =>
        {
            return Err(ctlproto::refuse(
                "nowindow",
                format!("no window with pid {}", pid),
            ));
        }
        Err(e) => {
            return Err(ctlproto::refuse(
                "error",
                format!("cannot connect: {}", e),
            ));
        }
    };

    let p = peer(&stream)
        .ok_or_else(|| ctlproto::refuse("error", "cannot read the peer"))?;
    let uid = unsafe { libc::getuid() };
    if p.uid != uid {
        return Err(ctlproto::refuse(
            "error",
            "the socket belongs to somebody else",
        ));
    }

    if let Err(e) = stream.write_all(line.as_bytes()) {
        return Err(ctlproto::refuse(
            "error",
            format!("cannot send the request: {}", e),
        ));
    }
    if let Err(e) = stream.write_all(b"\n") {
        return Err(ctlproto::refuse(
            "error",
            format!("cannot send the request: {}", e),
        ));
    }
    let _ = stream.flush();

    let deadline = limit.map(|d| Instant::now() + d);
    let mut buf = Vec::new();
    let mut block = [0u8; 16 * 1024];

    loop {
        if let Some(deadline) = deadline {
            let now = Instant::now();
            if now >= deadline {
                return Err(ctlproto::refuse("timeout", "the window does not answer"));
            }
            let rem = deadline - now;
            if stream.set_read_timeout(Some(rem)).is_err() {
                return Err(ctlproto::refuse("error", "cannot set the read timeout"));
            }
        } else if stream.set_read_timeout(None).is_err() {
            return Err(ctlproto::refuse("error", "cannot set the read timeout"));
        }

        match stream.read(&mut block) {
            Ok(0) => {
                return Err(ctlproto::refuse(
                    "error",
                    "the window closed the connection",
                ));
            }
            Ok(n) => {
                let chunk = &block[..n];
                if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                    buf.extend_from_slice(&chunk[..pos]);
                    if buf.len() > MAX_ANSWER {
                        return Err(ctlproto::refuse("error", "the answer is too long"));
                    }
                    break;
                }
                buf.extend_from_slice(chunk);
                if buf.len() > MAX_ANSWER {
                    return Err(ctlproto::refuse("error", "the answer is too long"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock
                    || e.kind() == io::ErrorKind::TimedOut =>
            {
                return Err(ctlproto::refuse("timeout", "the window does not answer"));
            }
            Err(e) => {
                return Err(ctlproto::refuse(
                    "error",
                    format!("cannot read the answer: {}", e),
                ));
            }
        }
    }

    let text = String::from_utf8(buf)
        .map_err(|_| ctlproto::refuse("error", "the answer is not UTF-8"))?;
    ctlproto::read_answer(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn temp_dir(tag: &str) -> PathBuf {
        let n = std::process::id();
        let c = std::sync::atomic::AtomicUsize::new(0);
        let _ = c;
        let base = std::env::temp_dir();
        let mut i = 0u32;
        loop {
            let p = base.join(format!("vctl-{}-{}-{}", tag, n, i));
            if !p.exists() {
                if fs::create_dir(&p).is_ok() {
                    return p;
                }
            }
            i += 1;
        }
    }

    fn cleanup(p: &Path) {
        let _ = fs::remove_dir_all(p);
    }

    #[test]
    fn round_trip() {
        let d = temp_dir("rt");
        let srv = Server::open_in(&d, 12345, move |asked| {
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(50));
                asked
                    .answer
                    .send(ctlproto::ok(serde_json::json!({"line": asked.line})));
            });
        })
        .unwrap();
        let v = ask(&d, 12345, "{\"cmd\":\"here\"}", Some(Duration::from_secs(2))).unwrap();
        assert_eq!(v["line"], "{\"cmd\":\"here\"}");
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn modes() {
        let d = temp_dir("mode");
        let srv = Server::open_in(&d, 12346, |_| {}).unwrap();
        let dm = fs::symlink_metadata(&d).unwrap();
        assert_eq!(dm.mode() & 0o777, 0o700);
        let fm = fs::symlink_metadata(d.join("window-12346.sock")).unwrap();
        assert_eq!(fm.mode() & 0o777, 0o600);
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn link_folder_refused() {
        let d = temp_dir("link");
        let real = d.join("real");
        fs::create_dir(&real).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let r = Server::open_in(&link, 12347, |_| {});
        assert!(r.is_err());
        cleanup(&d);
    }

    #[test]
    fn loose_folder_fixed() {
        let d = temp_dir("loose");
        fs::set_permissions(&d, Permissions::from_mode(0o755)).unwrap();
        let srv = Server::open_in(&d, 12348, |_| {}).unwrap();
        let dm = fs::symlink_metadata(&d).unwrap();
        assert_eq!(dm.mode() & 0o777, 0o700);
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn peer_pair() {
        let d = temp_dir("peer");
        let listener = UnixListener::bind(d.join("s")).unwrap();
        let client = UnixStream::connect(d.join("s")).unwrap();
        let (server, _) = listener.accept().unwrap();
        let p = peer(&client).unwrap();
        assert_eq!(p.pid, std::process::id() as i32);
        assert_eq!(p.uid, unsafe { libc::getuid() });
        assert!(trusted(p));
        let _ = server;
        cleanup(&d);
    }

    #[test]
    fn trust_checks() {
        let uid = unsafe { libc::getuid() };
        assert!(!trusted(Peer { pid: 0, uid }));
        assert!(!trusted(Peer { pid: -1, uid }));
        assert!(!trusted(Peer { pid: 1, uid: uid.wrapping_add(1) }));
        if uid != 0 {
            assert!(!trusted(Peer { pid: 1, uid }));
        }
    }

    #[test]
    fn hangup_sets_gone() {
        let d = temp_dir("gone");
        let (tx, rx) = mpsc::channel::<Asked>();
        let srv = Server::open_in(&d, 12349, move |asked| {
            let _ = tx.send(asked);
        })
        .unwrap();
        let mut c = UnixStream::connect(d.join("window-12349.sock")).unwrap();
        c.write_all(b"{\"cmd\":\"here\"}\n").unwrap();
        let asked = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        drop(c);
        let start = Instant::now();
        while !asked.answer.gone() && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(asked.answer.gone());
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn dropped_answer_gives_error() {
        let d = temp_dir("drop");
        let srv = Server::open_in(&d, 12350, |_| {}).unwrap();
        let r = ask(&d, 12350, "{\"cmd\":\"here\"}", Some(Duration::from_secs(2)));
        assert!(r.is_err());
        if let Err(e) = r {
            assert_eq!(e.code, "error");
        }
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn no_newline_no_long_hold() {
        let d = temp_dir("nonl");
        let srv = Server::open_in(&d, 12351, |_| {}).unwrap();
        let mut c = UnixStream::connect(d.join("window-12351.sock")).unwrap();
        c.write_all(b"{\"cmd\":\"here\"}").unwrap();
        let start = Instant::now();
        let mut buf = [0u8; 256];
        let _ = c.set_read_timeout(Some(Duration::from_secs(4)));
        let _ = c.read(&mut buf);
        assert!(start.elapsed() <= Duration::from_secs(4));
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn windows_finds_and_cleans() {
        let d = temp_dir("win");
        let srv = Server::open_in(&d, 12352, |_| {}).unwrap();
        let dead = d.join("window-12353.sock");
        {
            let l = UnixListener::bind(&dead).unwrap();
            drop(l);
        }
        let pids = windows_in(&d);
        assert!(pids.contains(&12352));
        assert!(!dead.exists());
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn drop_removes_file() {
        let d = temp_dir("dropfile");
        let srv = Server::open_in(&d, 12354, |_| {}).unwrap();
        let p = d.join("window-12354.sock");
        assert!(p.exists());
        drop(srv);
        assert!(!p.exists());
        cleanup(&d);
    }

    #[test]
    fn too_long_request_then_next() {
        let d = temp_dir("long");
        let srv = Server::open_in(&d, 12355, |asked| {
            asked.answer.send(ctlproto::ok(serde_json::json!({"ok": true})));
        })
        .unwrap();
        let mut c = UnixStream::connect(d.join("window-12355.sock")).unwrap();
        let big = vec![b'a'; ctlproto::MAX_REQUEST + 10];
        let _ = c.write_all(&big);
        let _ = c.write_all(b"\n");
        let mut buf = [0u8; 256];
        let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = c.read(&mut buf);
        let v = ask(&d, 12355, "{\"cmd\":\"here\"}", Some(Duration::from_secs(2)));
        assert!(v.is_ok());
        drop(srv);
        cleanup(&d);
    }

    #[test]
    fn big_request_whole() {
        let d = temp_dir("big");
        let (tx, rx) = mpsc::channel::<String>();
        let srv = Server::open_in(&d, 12356, move |asked| {
            let _ = tx.send(asked.line.clone());
            asked
                .answer
                .send(ctlproto::ok(serde_json::json!({"ok": true})));
        })
        .unwrap();
        let payload = "a".repeat(900_000);
        let line = format!("{{\"cmd\":\"here\",\"pad\":\"{}\"}}", payload);
        let v = ask(&d, 12356, &line, Some(Duration::from_secs(5)));
        assert!(v.is_ok());
        let got = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got, line);
        drop(srv);
        cleanup(&d);
    }
}
