//! A thread between the program and VTE.
//!
//! A shell runs on its own terminal, the REAL pty. The relay puts a second pty between them:
//!
//!     program <-> REAL pty slave | REAL master <-> relay thread <-> queue <-> main thread <-> VTE
//!
//! The relay thread reads the output of the program from the REAL master, shows it to a
//! `crate::progscan::Scanner` (which cuts out some sequences and gives events), and pushes the bytes
//! into a queue (`crate::feedpipe`). The main thread takes them out and calls `Terminal::feed`.
//! When VTE is slow, the queue is full, the thread does not read, and the program waits: the same
//! flow control as before.
//!
//! Keys and answers of VTE go the other way: VTE writes them to the master of a second pty, the
//! relay thread reads them from its slave and writes them to the REAL master. The second pty is in
//! raw mode: no echo, no line editing, bytes pass unchanged. It also carries the size and the end
//! of the program.
//!
//! The relay thread never touches GTK. It uses only std and libc, and it is Unix only (Linux and macOS).

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::feedpipe::{FeedEnd, FeedPipe};
use crate::gate::Gate;
use crate::progscan::Take;

pub use crate::gate::{OnEvent, Reply};

/// What a relay read and did not show, for the next relay.
#[derive(Debug, Default)]
pub struct Left {
    pub output: Vec<u8>,
    pub input: Vec<u8>,
}

/// Packet mode of a pty master on or off (`TIOCPKT`). VTE needs it on. Errors are ignored.
pub fn packet_mode(fd: BorrowedFd<'_>, on: bool) {
    let mut v: libc::c_int = if on { 1 } else { 0 };
    // SAFETY: ioctl with TIOCPKT reads one int from the pointer; the pointer is valid for the call.
    unsafe {
        libc::ioctl(fd.as_raw_fd(), libc::TIOCPKT as _, &mut v);
    }
}

/// The relay thread and the handle that wakes it. Dropping it ends the thread:
/// the wake stream closes and the thread sees end of file.
pub struct Relay {
    wake: UnixStream,
    take: Arc<AtomicU8>,
    cell: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    go_list: Arc<Mutex<Vec<(u64, Vec<u8>)>>>,
    handle: Option<std::thread::JoinHandle<Left>>,
}

impl Relay {
    /// `real` = the master of the pty of the program (it is duplicated here; the caller keeps its own).
    /// `first` = bytes another relay read and did not show.
    /// Returns the relay and the master for VTE.
    pub fn start(
        real: BorrowedFd<'_>,
        take: Take,
        first: Vec<u8>,
        notify: Box<dyn Fn() + Send + Sync>,
        on_event: OnEvent,
    ) -> std::io::Result<(Relay, OwnedFd, FeedEnd)> {
        let real_fd = dup_cloexec(real.as_raw_fd())?;
        set_nonblock(real_fd.as_raw_fd())?;

        let master_fd = open_pty_master()?;
        let slave_path = pts_name(master_fd.as_raw_fd())?;
        let quick_fd = open_pty_slave(&slave_path)?;

        set_cloexec(master_fd.as_raw_fd())?;
        set_nonblock(master_fd.as_raw_fd())?;
        set_cloexec(quick_fd.as_raw_fd())?;
        set_nonblock(quick_fd.as_raw_fd())?;

        // The second pty is raw, but it keeps the erase character of the real pty.
        // SAFETY: zeroed termios is a valid all-zero value.
        let mut real_termios: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: tcgetattr writes into the termios struct; the fd is valid.
        let real_ok = unsafe { libc::tcgetattr(real.as_raw_fd(), &mut real_termios) } == 0;
        // SAFETY: zeroed termios is a valid all-zero value.
        let mut slave_termios: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: tcgetattr writes into the termios struct; the fd is valid.
        if unsafe { libc::tcgetattr(quick_fd.as_raw_fd(), &mut slave_termios) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if real_ok {
            slave_termios.c_cc[libc::VERASE] = real_termios.c_cc[libc::VERASE];
        }
        // SAFETY: cfmakeraw only changes fields of the given termios struct.
        unsafe { libc::cfmakeraw(&mut slave_termios) };
        // SAFETY: tcsetattr reads the termios struct; the fd is valid.
        if unsafe { libc::tcsetattr(quick_fd.as_raw_fd(), libc::TCSANOW, &slave_termios) } != 0 {
            return Err(std::io::Error::last_os_error());
        }

        // Copy the window size of the real pty to the second one.
        // SAFETY: zeroed winsize is a valid all-zero value.
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: TIOCGWINSZ writes a winsize struct; the pointer is valid.
        if unsafe { libc::ioctl(real.as_raw_fd(), libc::TIOCGWINSZ as _, &mut ws) } == 0 {
            // SAFETY: TIOCSWINSZ reads a winsize struct; the pointer is valid.
            unsafe {
                libc::ioctl(quick_fd.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
            }
        }

        let (wake_ours, wake_theirs) = UnixStream::pair()?;
        wake_ours.set_nonblocking(true)?;
        wake_theirs.set_nonblocking(true)?;

        // The FeedPipe has its own wake pair: one byte means "there is room again".
        let (pipe_wake_tx, pipe_wake_rx) = UnixStream::pair()?;
        pipe_wake_tx.set_nonblocking(true)?;
        pipe_wake_rx.set_nonblocking(true)?;
        let pipe_wake = Box::new(move || {
            let b = 1u8;
            // SAFETY: write one byte to a valid fd; errors are ignored.
            unsafe {
                libc::write(pipe_wake_tx.as_raw_fd(), (&b as *const u8).cast(), 1);
            }
        });

        let (pipe, end) = crate::feedpipe::pair(pipe_wake, notify);

        // Only after the second pty is ready: switch packet mode off on the real master.
        packet_mode(real, false);

        let take_bits = take_to_bits(take);
        let take_shared = Arc::new(AtomicU8::new(take_bits));
        let cell = Arc::new(AtomicU32::new(0));
        let running = Arc::new(AtomicBool::new(true));
        let go_list = Arc::new(Mutex::new(Vec::new()));

        let take_thread = Arc::clone(&take_shared);
        let cell_thread = Arc::clone(&cell);
        let running_thread = Arc::clone(&running);
        let go_thread = Arc::clone(&go_list);
        let gate = Gate::new(take, on_event);

        let spawn = std::thread::Builder::new()
            .name("relay".to_string())
            .stack_size(256 * 1024)
            .spawn(move || {
                run(
                    real_fd,
                    quick_fd,
                    wake_theirs,
                    pipe,
                    pipe_wake_rx,
                    gate,
                    take_thread,
                    cell_thread,
                    running_thread,
                    go_thread,
                    first,
                )
            });

        let handle = match spawn {
            Ok(h) => h,
            Err(e) => {
                packet_mode(real, true);
                return Err(e);
            }
        };

        Ok((
            Relay {
                wake: wake_ours,
                take: take_shared,
                cell,
                running,
                go_list,
                handle: Some(handle),
            },
            master_fd,
            end,
        ))
    }

    /// Other switches; they count from the next sequence on.
    pub fn set_take(&self, take: Take) {
        self.take.store(take_to_bits(take), Ordering::Relaxed);
        let _ = (&self.wake).write(&[2u8]);
    }

    /// VTE changed the size of its pty or of its letters: the thread gives both to the real pty at once.
    pub fn set_cell(&self, width: u32, height: u32) {
        let w = width.min(65535);
        let h = height.min(65535);
        self.cell.store((w << 16) | h, Ordering::Relaxed);
        let _ = (&self.wake).write(&[1u8]);
    }

    /// The window placed the picture of wait `number`: `bytes` go to VTE first, then the rest.
    pub fn go(&self, number: u64, bytes: Vec<u8>) {
        if let Ok(mut list) = self.go_list.lock() {
            list.push((number, bytes));
        }
        let _ = (&self.wake).write(&[3u8]);
    }

    /// Stop at a clean place: a marker with a number >= gate::FREEZE goes to VTE behind the last byte,
    /// and nothing more is read from the program.
    pub fn freeze(&self) {
        let _ = (&self.wake).write(&[4u8]);
    }

    /// Go on after a freeze: the tab stays.
    pub fn thaw(&self) {
        let _ = (&self.wake).write(&[5u8]);
    }

    /// True until the thread ended.
    #[allow(dead_code)] // used by tests
    pub fn running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    /// Stop the thread and take what it holds: output not shown and input not given to the program.
    pub fn leave(self) -> Left {
        let _ = (&self.wake).write(&[6u8]);
        let handle = match self.handle {
            Some(h) => h,
            None => return Left::default(),
        };
        let end = Instant::now() + std::time::Duration::from_millis(500);
        while !handle.is_finished() {
            if Instant::now() >= end {
                eprintln!("relay: leave timed out");
                return Left::default();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        match handle.join() {
            Ok(left) => left,
            Err(_) => {
                eprintln!("relay: leave thread panicked");
                Left::default()
            }
        }
    }
}

fn dup_cloexec(fd: RawFd) -> std::io::Result<OwnedFd> {
    // SAFETY: fcntl with F_DUPFD_CLOEXEC duplicates the fd; the result is checked.
    let n = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if n < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: n is a fresh fd owned by us.
    Ok(unsafe { OwnedFd::from_raw_fd(n) })
}

fn set_cloexec(fd: RawFd) -> std::io::Result<()> {
    // SAFETY: fcntl with F_GETFD/F_SETFD only changes the close-on-exec flag.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: as above.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn set_nonblock(fd: RawFd) -> std::io::Result<()> {
    // SAFETY: fcntl with F_GETFL/F_SETFL only changes the file status flags.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: as above.
    if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn open_pty_master() -> std::io::Result<OwnedFd> {
    // SAFETY: posix_openpt opens a new pty master; the result is checked.
    let fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd is a fresh fd owned by us.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: grantpt and unlockpt take a valid master fd.
    if unsafe { libc::grantpt(owned.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: as above.
    if unsafe { libc::unlockpt(owned.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(owned)
}

fn pts_name(master: RawFd) -> std::io::Result<String> {
    // ptsname returns a pointer to ONE static buffer of the process: hold a lock from the call
    // until the text is copied, or two threads get each other's pty name.
    static NAME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = NAME.lock().unwrap_or_else(|p| p.into_inner());
    // SAFETY: ptsname returns a pointer to a static string; we copy it at once while holding the lock.
    let p = unsafe { libc::ptsname(master) };
    if p.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: p is a valid C string.
    let s = unsafe { std::ffi::CStr::from_ptr(p) };
    Ok(s.to_string_lossy().into_owned())
}

fn open_pty_slave(path: &str) -> std::io::Result<OwnedFd> {
    let c = std::ffi::CString::new(path).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad pty name"))?;
    // SAFETY: open reads a valid C string path; the result is checked.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: fd is a fresh fd owned by us.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

// The five switches of Take are stored as bits in an AtomicU8.
fn take_to_bits(t: Take) -> u8 {
    let mut bits = 0u8;
    if t.clipboard {
        bits |= 1;
    }
    if t.notes {
        bits |= 2;
    }
    if t.keys {
        bits |= 4;
    }
    if t.pictures {
        bits |= 8;
    }
    if t.sync {
        bits |= 16;
    }
    bits
}

fn take_from_bits(bits: u8) -> Take {
    Take {
        clipboard: bits & 1 != 0,
        notes: bits & 2 != 0,
        keys: bits & 4 != 0,
        pictures: bits & 8 != 0,
        sync: bits & 16 != 0,
    }
}

/// Read what the real master has, until WouldBlock or the buffer is full.
/// Returns the number of bytes read and true when the program ended.
fn read_more(mut real: &std::fs::File, raw: &mut [u8], mut got: usize) -> (usize, bool) {
    let mut ended = false;
    loop {
        if got >= raw.len() {
            break;
        }
        match real.read(&mut raw[got..]) {
            Ok(0) => {
                ended = true;
                break;
            }
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => {
                ended = true;
                break;
            }
        }
    }
    (got, ended)
}

#[allow(clippy::too_many_arguments)]
fn run(
    real: OwnedFd,
    quick_fd: OwnedFd,
    wake: UnixStream,
    pipe: FeedPipe,
    pipe_wake: UnixStream,
    mut gate: Gate,
    take: Arc<AtomicU8>,
    cell: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
    go_list: Arc<Mutex<Vec<(u64, Vec<u8>)>>>,
    first: Vec<u8>,
) -> Left {
    let real = std::fs::File::from(real);
    let quick = std::fs::File::from(quick_fd);
    let real_fd = real.as_raw_fd();
    let quick_fd = quick.as_raw_fd();
    let wake_fd = wake.as_raw_fd();
    let pipe_wake_fd = pipe_wake.as_raw_fd();

    let mut raw = vec![0u8; 64 * 1024];
    let mut out: Vec<u8> = Vec::new();
    let mut inp: Vec<u8> = Vec::new();
    let mut inp_at: usize = 0;
    let mut last_size: Option<libc::winsize> = None;
    let mut program_ended = false;
    let mut last_take = take.load(Ordering::Relaxed);

    // Bytes another relay read and did not show.
    if !first.is_empty() {
        gate.output(&first, Instant::now(), &mut out, &mut inp);
        if !out.is_empty() {
            pipe.push(&mut out);
        }
    }

    loop {
        if pipe.dead() {
            running.store(false, Ordering::Relaxed);
            return Left::default();
        }

        // Pick up a new Take before the next sequence.
        let bits = take.load(Ordering::Relaxed);
        if bits != last_take {
            last_take = bits;
            gate.set_take(take_from_bits(bits));
        }

        let mut fds = [
            libc::pollfd { fd: -1, events: 0, revents: 0 },
            libc::pollfd { fd: -1, events: 0, revents: 0 },
            libc::pollfd { fd: wake_fd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: pipe_wake_fd, events: libc::POLLIN, revents: 0 },
        ];

        // Real master: read program output when the gate is open and the pipe has room;
        // write program input when inp has bytes.
        if !program_ended && gate.open() && pipe.room() {
            fds[0].fd = real_fd;
            fds[0].events |= libc::POLLIN;
        }
        if inp_at < inp.len() {
            fds[0].fd = real_fd;
            fds[0].events |= libc::POLLOUT;
        }

        // Second pty slave: read VTE input when inp is empty.
        if inp_at >= inp.len() {
            fds[1].fd = quick_fd;
            fds[1].events |= libc::POLLIN;
        }

        let timeout = match gate.deadline() {
            Some(d) => {
                let now = Instant::now();
                if d <= now {
                    0
                } else {
                    let micros = d.duration_since(now).as_micros();
                    let ms = (micros + 999) / 1000;
                    ms.min(i32::MAX as u128) as i32
                }
            }
            None => -1,
        };

        // SAFETY: poll reads and writes the pollfd array; the pointers are valid for the call.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }

        if let Some(d) = gate.deadline() {
            let now = Instant::now();
            if now >= d {
                gate.tick(now, &mut out, &mut inp);
                if !out.is_empty() {
                    pipe.push(&mut out);
                }
            }
        }

        // Pipe wake: there is room again. Empty it.
        if fds[3].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let mut buf = [0u8; 64];
            loop {
                match (&pipe_wake).read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }

        // Wake: a byte means size changed, take changed, go, freeze, thaw or leave; end of file means stop.
        if fds[2].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let mut buf = [0u8; 64];
            loop {
                match (&wake).read(&mut buf) {
                    Ok(0) => {
                        running.store(false, Ordering::Relaxed);
                        return Left::default();
                    }
                    Ok(n) => {
                        for &b in &buf[..n] {
                            if b == 1 {
                                if copy_size(quick_fd, real_fd, &mut last_size, cell.load(Ordering::Relaxed)) {
                                    gate.tell(crate::progscan::Event::Sized, &mut inp);
                                }
                            } else if b == 3 {
                                let list = match go_list.lock() {
                                    Ok(mut l) => std::mem::take(&mut *l),
                                    Err(_) => Vec::new(),
                                };
                                let now = Instant::now();
                                for (number, bytes) in list {
                                    gate.go(number, &bytes, now, &mut out, &mut inp);
                                }
                                if !out.is_empty() {
                                    pipe.push(&mut out);
                                }
                            } else if b == 4 {
                                let now = Instant::now();
                                gate.freeze(now, &mut out, &mut inp);
                                if !out.is_empty() {
                                    pipe.push(&mut out);
                                }
                            } else if b == 5 {
                                let now = Instant::now();
                                gate.thaw(now, &mut out, &mut inp);
                                if !out.is_empty() {
                                    pipe.push(&mut out);
                                }
                            } else if b == 6 {
                                return do_leave(&quick, quick_fd, &real, real_fd, &mut gate, &mut inp, inp_at, cell.load(Ordering::Relaxed));
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        running.store(false, Ordering::Relaxed);
                        return Left::default();
                    }
                }
            }
            // Pick up a new Take before the next sequence.
            let bits = take.load(Ordering::Relaxed);
            if bits != last_take {
                last_take = bits;
                gate.set_take(take_from_bits(bits));
            }
        }

        // Real master readable or hung up.
        if fds[0].fd == real_fd && fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let (got, ended) = read_more(&real, &mut raw, 0);
            if ended {
                program_ended = true;
            }
            if got > 0 {
                gate.output(&raw[..got], Instant::now(), &mut out, &mut inp);
                if !out.is_empty() {
                    pipe.push(&mut out);
                }
            }
            if program_ended {
                gate.finish(&mut out);
                if !out.is_empty() {
                    pipe.push(&mut out);
                }
                pipe.finish(OwnedFd::from(quick));
                running.store(false, Ordering::Relaxed);
                return Left::default();
            }
        }

        // Second pty slave readable: VTE input.
        if fds[1].fd == quick_fd && fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            let mut got = 0usize;
            loop {
                if got >= raw.len() {
                    break;
                }
                match (&quick).read(&mut raw[got..]) {
                    Ok(0) => {
                        running.store(false, Ordering::Relaxed);
                        return Left::default();
                    }
                    Ok(n) => got += n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => {
                        running.store(false, Ordering::Relaxed);
                        return Left::default();
                    }
                }
            }
            if got > 0 {
                if copy_size(quick_fd, real_fd, &mut last_size, cell.load(Ordering::Relaxed)) {
                    gate.tell(crate::progscan::Event::Sized, &mut inp);
                }
                gate.input(&raw[..got], &mut inp);
            }
        }

        // Write inp to the real master.
        if inp_at < inp.len() {
            match (&real).write(&inp[inp_at..]) {
                Ok(0) => {}
                Ok(n) => inp_at += n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => {
                    // The program ended: throw inp away.
                    inp.clear();
                    inp_at = 0;
                }
            }
            if inp_at >= inp.len() {
                inp.clear();
                inp_at = 0;
                if inp.capacity() > 256 * 1024 {
                    inp.shrink_to(64 * 1024);
                }
            }
        }

        // If the program ended and all output is given, stop.
        if program_ended && out.is_empty() {
            running.store(false, Ordering::Relaxed);
            return Left::default();
        }
    }

    running.store(false, Ordering::Relaxed);
    Left::default()
}

/// On leave: read all VTE sent, give it to the gate, write what we can to the program,
/// and return what is left. Does not read the real master.
fn do_leave(
    mut quick: &std::fs::File,
    quick_fd: RawFd,
    mut real: &std::fs::File,
    real_fd: RawFd,
    gate: &mut Gate,
    inp: &mut Vec<u8>,
    mut inp_at: usize,
    cell: u32,
) -> Left {
    let mut raw = vec![0u8; 64 * 1024];
    let mut got = 0usize;
    loop {
        if got >= raw.len() {
            break;
        }
        match quick.read(&mut raw[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if got > 0 {
        let mut last_size: Option<libc::winsize> = None;
        copy_size(quick_fd, real_fd, &mut last_size, cell);
        gate.input(&raw[..got], inp);
    }
    while inp_at < inp.len() {
        match real.write(&inp[inp_at..]) {
            Ok(0) => break,
            Ok(n) => inp_at += n,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let remaining = inp[inp_at..].to_vec();
    let output = gate.leave();
    Left { output, input: remaining }
}

/// Fill the pixel sizes of a window size from the cell size when VTE left them 0.
/// `cell` holds the width in the high 16 bits and the height in the low 16 bits; 0 = not known.
fn with_pixels(mut ws: libc::winsize, cell: u32) -> libc::winsize {
    if cell == 0 {
        return ws;
    }
    let cw = cell >> 16;
    let ch = cell & 0xffff;
    if ws.ws_xpixel == 0 {
        ws.ws_xpixel = (ws.ws_col as u32).saturating_mul(cw).min(65535) as u16;
    }
    if ws.ws_ypixel == 0 {
        ws.ws_ypixel = (ws.ws_row as u32).saturating_mul(ch).min(65535) as u16;
    }
    ws
}

fn copy_size(slave_fd: RawFd, real_fd: RawFd, last: &mut Option<libc::winsize>, cell: u32) -> bool {
    // SAFETY: zeroed winsize is a valid all-zero value.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: TIOCGWINSZ writes a winsize struct; the pointer is valid.
    if unsafe { libc::ioctl(slave_fd, libc::TIOCGWINSZ as _, &mut ws) } != 0 {
        return false;
    }
    let ws = with_pixels(ws, cell);
    let same = match last {
        Some(prev) => prev.ws_row == ws.ws_row && prev.ws_col == ws.ws_col && prev.ws_xpixel == ws.ws_xpixel && prev.ws_ypixel == ws.ws_ypixel,
        None => false,
    };
    if !same {
        // SAFETY: TIOCSWINSZ reads a winsize struct; the pointer is valid.
        unsafe {
            libc::ioctl(real_fd, libc::TIOCSWINSZ as _, &ws);
        }
        *last = Some(ws);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progscan::Event;
    use std::os::fd::{AsFd, AsRawFd};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn pair() -> (OwnedFd, OwnedFd) {
        let master = open_pty_master().unwrap();
        let path = pts_name(master.as_raw_fd()).unwrap();
        let slave = open_pty_slave(&path).unwrap();
        // SAFETY: zeroed termios is a valid all-zero value.
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: tcgetattr/tcsetattr on valid fds.
        unsafe {
            libc::tcgetattr(slave.as_raw_fd(), &mut t);
            libc::cfmakeraw(&mut t);
            libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &t);
        }
        set_nonblock(master.as_raw_fd()).unwrap();
        set_nonblock(slave.as_raw_fd()).unwrap();
        (master, slave)
    }

    fn read_until(fd: RawFd, want: &[u8], timeout: Duration) -> Vec<u8> {
        let mut got = Vec::new();
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: poll on one valid fd.
            let n = unsafe { libc::poll(&mut p, 1, 50) };
            if n > 0 && p.revents & libc::POLLIN != 0 {
                let mut buf = [0u8; 4096];
                // SAFETY: read into a local buffer.
                let r = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                if r > 0 {
                    got.extend_from_slice(&buf[..r as usize]);
                    if want.is_empty() {
                        return got;
                    }
                    if got.windows(want.len()).any(|w| w == want) {
                        return got;
                    }
                } else if r == 0 {
                    break;
                }
            }
        }
        got
    }

    fn read_n(fd: RawFd, count: usize, timeout: Duration) -> Vec<u8> {
        let mut got = Vec::with_capacity(count);
        let end = Instant::now() + timeout;
        while got.len() < count && Instant::now() < end {
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: poll on one valid fd.
            let n = unsafe { libc::poll(&mut p, 1, 50) };
            if n > 0 && p.revents & libc::POLLIN != 0 {
                let mut buf = [0u8; 4096];
                // SAFETY: read into a local buffer.
                let r = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                if r > 0 {
                    let take = (r as usize).min(count - got.len());
                    got.extend_from_slice(&buf[..take]);
                } else if r == 0 {
                    break;
                }
            }
        }
        got
    }

    fn write_all(fd: RawFd, data: &[u8]) {
        let mut at = 0;
        let end = Instant::now() + Duration::from_secs(20);
        while at < data.len() {
            if Instant::now() >= end {
                panic!("write_all timed out");
            }
            // SAFETY: write from a valid slice.
            let n = unsafe { libc::write(fd, data[at..].as_ptr().cast(), data.len() - at) };
            if n > 0 {
                at += n as usize;
            } else {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::Interrupted {
                    std::thread::sleep(Duration::from_millis(1));
                } else {
                    panic!("write_all failed: {}", e);
                }
            }
        }
    }

    fn read_end(end: &FeedEnd, want: usize, timeout: Duration) -> Vec<u8> {
        let mut got = Vec::new();
        let end_at = Instant::now() + timeout;
        while got.len() < want && Instant::now() < end_at {
            let piece = end.take(usize::MAX);
            if !piece.is_empty() {
                got.extend_from_slice(&piece);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        got
    }

    fn read_end_until(end: &FeedEnd, needle: &[u8], timeout: Duration) -> Vec<u8> {
        let mut got = Vec::new();
        let end_at = Instant::now() + timeout;
        while Instant::now() < end_at {
            let piece = end.take(usize::MAX);
            if !piece.is_empty() {
                got.extend_from_slice(&piece);
                if got.windows(needle.len()).any(|w| w == needle) {
                    return got;
                }
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        got
    }

    #[test]
    fn text_both_ways() {
        let (real, prog) = pair();
        let (relay, vte, end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let msg = b"hello \xe0\xae\xa4\xe0\xae\xae\xe0\xae\xbf\xe0\xae\xb4\xe0\xaf\x8d \0 world";
        write_all(prog.as_raw_fd(), msg);
        let got = read_end_until(&end, msg, Duration::from_secs(5));
        assert!(got.windows(msg.len()).any(|w| w == msg));
        write_all(vte.as_raw_fd(), b"from vte");
        let got = read_until(prog.as_raw_fd(), b"from vte", Duration::from_secs(5));
        assert!(got.windows(8).any(|w| w == b"from vte"));
        drop(relay);
    }

    #[test]
    fn osc52_event_and_take() {
        let (real, prog) = pair();
        let (tx, rx) = mpsc::channel();
        let (relay, _vte, end) = Relay::start(
            real.as_fd(),
            Take::ALL,
            Vec::new(),
            Box::new(|| {}),
            Box::new(move |ev| {
                let _ = tx.send(ev);
                Reply::default()
            }),
        )
        .unwrap();
        let seq = b"\x1b]52;c;SGVsbG8=\x07";
        write_all(prog.as_raw_fd(), seq);
        write_all(prog.as_raw_fd(), b"mark1");
        let got = read_end_until(&end, b"mark1", Duration::from_secs(5));
        assert!(!got.windows(seq.len()).any(|w| w == seq));
        assert!(got.windows(5).any(|w| w == b"mark1"));
        let ev = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(ev, Event::Clipboard(b"c;SGVsbG8=".to_vec()));
        relay.set_take(Take::NONE);
        std::thread::sleep(Duration::from_millis(50));
        write_all(prog.as_raw_fd(), seq);
        write_all(prog.as_raw_fd(), b"mark2");
        let got = read_end_until(&end, b"mark2", Duration::from_secs(5));
        assert!(got.windows(seq.len()).any(|w| w == seq));
        assert!(got.windows(5).any(|w| w == b"mark2"));
        drop(relay);
    }

    #[test]
    fn answer_reaches_program() {
        let (real, prog) = pair();
        let (relay, _vte, _end) = Relay::start(
            real.as_fd(),
            Take::ALL,
            Vec::new(),
            Box::new(|| {}),
            Box::new(|ev| match ev {
                Event::KeysAsk => Reply {
                    send: b"answer".to_vec(),
                    wait: false,
                },
                _ => Reply::default(),
            }),
        )
        .unwrap();
        write_all(prog.as_raw_fd(), b"\x1b[?u");
        let got = read_until(prog.as_raw_fd(), b"answer", Duration::from_secs(5));
        assert!(got.windows(6).any(|w| w == b"answer"));
        drop(relay);
    }

    #[test]
    fn size_is_copied() {
        let (real, prog) = pair();
        let (relay, vte, _end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        // SAFETY: zeroed winsize is a valid all-zero value.
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        ws.ws_row = 40;
        ws.ws_col = 120;
        // SAFETY: TIOCSWINSZ on a valid master.
        unsafe {
            libc::ioctl(vte.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
        }
        relay.set_cell(0, 0);
        // SAFETY: zeroed winsize is a valid all-zero value.
        let mut got: libc::winsize = unsafe { std::mem::zeroed() };
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            // SAFETY: TIOCGWINSZ on a valid slave.
            unsafe {
                libc::ioctl(prog.as_raw_fd(), libc::TIOCGWINSZ as _, &mut got);
            }
            if got.ws_row == 40 && got.ws_col == 120 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!((got.ws_row, got.ws_col), (40, 120));
        drop(relay);
    }

    #[test]
    fn eight_megabytes_in_order() {
        let (real, prog) = pair();
        let (relay, _vte, end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let total = 8 * 1024 * 1024;
        let prog_fd = prog.as_raw_fd();
        let writer = std::thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            let mut sent = 0usize;
            while sent < total {
                let n = buf.len().min(total - sent);
                for i in 0..n {
                    buf[i] = (sent + i) as u8;
                }
                write_all(prog_fd, &buf[..n]);
                sent += n;
            }
        });
        std::thread::sleep(Duration::from_millis(200));
        let got = read_end(&end, total, Duration::from_secs(20));
        writer.join().unwrap();
        assert_eq!(got.len(), total);
        for (i, b) in got.iter().enumerate() {
            assert_eq!(*b, i as u8);
        }
        drop(relay);
    }

    #[test]
    fn large_paste_and_output() {
        let (real, prog) = pair();
        let (relay, vte, _end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let total = 300 * 1024;
        let vte_fd = vte.as_raw_fd();
        let vte_writer = std::thread::spawn(move || {
            let buf = vec![b'x'; 4096];
            let mut sent = 0usize;
            while sent < total {
                let n = buf.len().min(total - sent);
                write_all(vte_fd, &buf[..n]);
                sent += n;
            }
        });
        std::thread::sleep(Duration::from_millis(200));
        let got = read_n(prog.as_raw_fd(), total, Duration::from_secs(5));
        vte_writer.join().unwrap();
        assert_eq!(got.len(), total);
        drop(relay);
    }

    #[test]
    fn program_close_ends_after_output() {
        let (real, prog) = pair();
        let (relay, vte, end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let total = 20 * 1024;
        let prog_fd = prog.as_raw_fd();
        let writer = std::thread::spawn(move || {
            let buf = vec![b'y'; total];
            write_all(prog_fd, &buf);
            drop(prog);
        });
        let got = read_end(&end, total, Duration::from_secs(5));
        writer.join().unwrap();
        assert_eq!(got.len(), total);
        let end_at = Instant::now() + Duration::from_secs(2);
        while relay.running() && Instant::now() < end_at {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!relay.running());
        // One more take closes the handle, then the master reports the end.
        let _ = end.take(usize::MAX);
        drop(end);
        let mut p = libc::pollfd { fd: vte.as_raw_fd(), events: libc::POLLIN | libc::POLLHUP, revents: 0 };
        // SAFETY: poll on one valid fd.
        let n = unsafe { libc::poll(&mut p, 1, 2000) };
        assert!(n > 0 && p.revents & (libc::POLLHUP | libc::POLLIN | libc::POLLERR) != 0);
        drop(relay);
    }

    #[test]
    fn drop_gives_hangup() {
        let (real, prog) = pair();
        let (relay, vte, _end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        drop(real);
        drop(relay);
        let mut p = libc::pollfd { fd: prog.as_raw_fd(), events: libc::POLLIN | libc::POLLHUP, revents: 0 };
        // SAFETY: poll on one valid fd.
        let n = unsafe { libc::poll(&mut p, 1, 2000) };
        assert!(n > 0 && p.revents & (libc::POLLHUP | libc::POLLIN | libc::POLLERR) != 0);
        drop(vte);
    }

    #[test]
    fn panic_in_event_does_not_stop_output() {
        let (real, prog) = pair();
        let (relay, _vte, end) = Relay::start(
            real.as_fd(),
            Take::ALL,
            Vec::new(),
            Box::new(|| {}),
            Box::new(|_| -> Reply { panic!("boom") }),
        )
        .unwrap();
        write_all(prog.as_raw_fd(), b"\x1b]52;c;SGVsbG8=\x07after");
        let got = read_end_until(&end, b"after", Duration::from_secs(5));
        assert!(got.windows(5).any(|w| w == b"after"));
        drop(relay);
    }

    #[test]
    fn pixels_from_cell() {
        // SAFETY: zeroed winsize is a valid all-zero value.
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        ws.ws_row = 24;
        ws.ws_col = 80;
        let cell = (10u32 << 16) | 20u32;
        let got = with_pixels(ws, cell);
        assert_eq!((got.ws_xpixel, got.ws_ypixel), (800, 480));
        let got = with_pixels(ws, 0);
        assert_eq!((got.ws_xpixel, got.ws_ypixel), (0, 0));
        ws.ws_xpixel = 640;
        ws.ws_ypixel = 400;
        let got = with_pixels(ws, cell);
        assert_eq!((got.ws_xpixel, got.ws_ypixel), (640, 400));
    }

    #[test]
    fn take_bits_round_trip() {
        for bits in 0u8..32 {
            let t = take_from_bits(bits);
            assert_eq!(take_to_bits(t), bits, "bits {} did not round trip", bits);
        }
        assert_eq!(take_to_bits(Take::ALL), 31);
        assert_eq!(take_to_bits(Take::NONE), 0);
        assert_eq!(take_from_bits(31), Take::ALL);
        assert_eq!(take_from_bits(0), Take::NONE);
    }

    #[test]
    fn picture_waits_for_go() {
        let (real, prog) = pair();
        let (relay, _vte, end) = Relay::start(
            real.as_fd(),
            Take::ALL,
            Vec::new(),
            Box::new(|| {}),
            Box::new(|ev| match ev {
                Event::Sixel(_) => Reply {
                    send: Vec::new(),
                    wait: true,
                },
                _ => Reply::default(),
            }),
        )
        .unwrap();
        let sixel = b"\x1bPq#0;2;0;0;0#0~~\x1b\\";
        let mut out = b"before".to_vec();
        out.extend_from_slice(sixel);
        out.extend_from_slice(b"after");
        write_all(prog.as_raw_fd(), &out);
        let m = crate::gate::marker(1);
        let got = read_end_until(&end, &m, Duration::from_secs(5));
        assert!(got.windows(m.len()).any(|w| w == m.as_slice()));
        assert!(!got.windows(5).any(|w| w == b"after"));
        let quiet = read_end_until(&end, b"after", Duration::from_millis(100));
        assert!(!quiet.windows(5).any(|w| w == b"after"));
        relay.go(1, b"GO".to_vec());
        let got = read_end_until(&end, b"GOafter", Duration::from_secs(5));
        assert!(got.windows(7).any(|w| w == b"GOafter"));
        let prog_got = read_until(prog.as_raw_fd(), b"", Duration::from_millis(100));
        assert!(prog_got.is_empty());
        drop(relay);
    }

    #[test]
    fn picture_without_answer_goes_on() {
        let (real, prog) = pair();
        let (relay, _vte, end) = Relay::start(
            real.as_fd(),
            Take::ALL,
            Vec::new(),
            Box::new(|| {}),
            Box::new(|ev| match ev {
                Event::Sixel(_) => Reply {
                    send: Vec::new(),
                    wait: true,
                },
                _ => Reply::default(),
            }),
        )
        .unwrap();
        let sixel = b"\x1bPq#0;2;0;0;0#0~~\x1b\\";
        let mut out = b"before".to_vec();
        out.extend_from_slice(sixel);
        out.extend_from_slice(b"after");
        write_all(prog.as_raw_fd(), &out);
        let got = read_end_until(&end, b"after", Duration::from_secs(3));
        assert!(got.windows(5).any(|w| w == b"after"));
        drop(relay);
    }

    #[test]
    fn freeze_then_thaw() {
        let (real, prog) = pair();
        let (relay, _vte, end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        write_all(prog.as_raw_fd(), b"one");
        let got = read_end_until(&end, b"one", Duration::from_secs(5));
        assert!(got.windows(3).any(|w| w == b"one"));
        relay.freeze();
        let mut got = Vec::new();
        let end_at = Instant::now() + Duration::from_secs(5);
        let mut found = false;
        while Instant::now() < end_at {
            if take_marker(&mut got) {
                found = true;
                break;
            }
            let piece = end.take(usize::MAX);
            if !piece.is_empty() {
                got.extend_from_slice(&piece);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert!(found, "no freeze marker within 5 s");
        write_all(prog.as_raw_fd(), b"two");
        let quiet = read_end_until(&end, b"two", Duration::from_millis(200));
        assert!(!quiet.windows(3).any(|w| w == b"two"));
        relay.thaw();
        let got = read_end_until(&end, b"two", Duration::from_secs(5));
        assert!(got.windows(3).any(|w| w == b"two"));
        write_all(prog.as_raw_fd(), b"three");
        let got = read_end_until(&end, b"three", Duration::from_secs(5));
        assert!(got.windows(5).any(|w| w == b"three"));
        drop(relay);
    }

    #[test]
    fn leave_gives_the_input() {
        let (real, prog) = pair();
        // Do not read the real slave: fill it until the pty blocks.
        let (relay, vte, _end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let total = 16000usize;
        let data: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        write_all(vte.as_raw_fd(), &data);
        std::thread::sleep(Duration::from_millis(200));
        let left = relay.leave();
        let mut got = Vec::new();
        let mut last = Instant::now();
        while last.elapsed() < Duration::from_millis(300) {
            let mut p = libc::pollfd { fd: prog.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: poll on one valid fd.
            let n = unsafe { libc::poll(&mut p, 1, 50) };
            if n > 0 && p.revents & libc::POLLIN != 0 {
                let mut buf = [0u8; 4096];
                // SAFETY: read into a local buffer.
                let r = unsafe { libc::read(prog.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if r > 0 {
                    got.extend_from_slice(&buf[..r as usize]);
                    last = Instant::now();
                }
            }
        }
        got.extend_from_slice(&left.input);
        assert_eq!(got.len(), total);
        assert_eq!(got, data);
    }

    fn take_marker(got: &mut Vec<u8>) -> bool {
        const PREFIX: &[u8] = b"\x1b]666;vte.ext.vaanam.wait=";
        const SUFFIX: &[u8] = b"\x1b\\";
        let mut i = 0;
        while i + PREFIX.len() <= got.len() {
            if &got[i..i + PREFIX.len()] == PREFIX {
                let mut j = i + PREFIX.len();
                let mut num: u64 = 0;
                let mut digits = 0;
                while j < got.len() && got[j].is_ascii_digit() {
                    num = num * 10 + (got[j] - b'0') as u64;
                    j += 1;
                    digits += 1;
                }
                if digits > 0 && j + SUFFIX.len() <= got.len() && &got[j..j + SUFFIX.len()] == SUFFIX {
                    if num >= crate::gate::FREEZE {
                        got.drain(i..j + SUFFIX.len());
                        return true;
                    }
                }
            }
            i += 1;
        }
        false
    }

    fn first_diff(a: &[u8], b: &[u8]) -> String {
        let n = a.len().min(b.len());
        let mut i = 0;
        while i < n && a[i] == b[i] {
            i += 1;
        }
        let start = i.saturating_sub(30);
        let end_a = (i + 30).min(a.len());
        let end_b = (i + 30).min(b.len());
        format!(
            "first difference at {} (len {} vs {}): a={:?} b={:?}",
            i,
            a.len(),
            b.len(),
            &a[start..end_a],
            &b[start..end_b]
        )
    }

    #[test]
    fn ten_moves_lose_nothing() {
        let (real, prog) = pair();
        let total = 3 * 1024 * 1024;
        let mut stream: Vec<u8> = Vec::with_capacity(total + 1024);
        let mut number = 0usize;
        while stream.len() < total {
            if number % 3 == 0 {
                stream.extend_from_slice(b"\x1b[31m");
            }
            let line = format!("{}\n", number);
            stream.extend_from_slice(line.as_bytes());
            if number % 4 == 0 {
                stream.extend_from_slice("\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd} \u{1f600}".as_bytes());
            }
            number += 1;
        }
        let prog_fd = prog.as_raw_fd();
        let to_write = stream.clone();
        let writer = std::thread::spawn(move || {
            let sizes = [1usize, 3, 17, 200, 900, 3000, 4000];
            let mut at = 0usize;
            let mut k = 0usize;
            while at < to_write.len() {
                let n = sizes[k % sizes.len()].min(to_write.len() - at);
                write_all(prog_fd, &to_write[at..at + n]);
                at += n;
                k += 1;
            }
        });
        let mut first: Vec<u8> = Vec::new();
        let mut all: Vec<u8> = Vec::new();
        for _ in 0..10 {
            let (relay, _vte, end) = Relay::start(real.as_fd(), Take::NONE, first, Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
            let mut got = Vec::new();
            let end_at = Instant::now() + Duration::from_millis(10);
            while Instant::now() < end_at {
                let piece = end.take(usize::MAX);
                if !piece.is_empty() {
                    got.extend_from_slice(&piece);
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            relay.freeze();
            let end_at = Instant::now() + Duration::from_secs(5);
            let mut found = false;
            while Instant::now() < end_at {
                if take_marker(&mut got) {
                    found = true;
                    break;
                }
                let piece = end.take(usize::MAX);
                if !piece.is_empty() {
                    got.extend_from_slice(&piece);
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            assert!(found, "no freeze marker within 5 s");
            all.extend_from_slice(&got);
            let left = relay.leave();
            first = left.output;
            drop(end);
        }
        // The last relay runs until all bytes are there.
        let (relay, _vte, end) = Relay::start(real.as_fd(), Take::NONE, first, Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let mut last_byte = Instant::now();
        while all.len() < stream.len() {
            let piece = end.take(usize::MAX);
            if !piece.is_empty() {
                all.extend_from_slice(&piece);
                last_byte = Instant::now();
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
            if last_byte.elapsed() > Duration::from_secs(3) {
                break;
            }
        }
        drop(relay);
        writer.join().unwrap();
        assert_eq!(all.len(), stream.len(), "{}", first_diff(&all, &stream));
        assert!(all == stream, "{}", first_diff(&all, &stream));
    }

    #[test]
    fn input_reaches_the_program() {
        let (real, prog) = pair();
        let (relay, vte, _end) = Relay::start(real.as_fd(), Take::NONE, Vec::new(), Box::new(|| {}), Box::new(|_| Reply::default())).unwrap();
        let msg = b"from vte to the program";
        write_all(vte.as_raw_fd(), msg);
        let got = read_until(prog.as_raw_fd(), msg, Duration::from_secs(5));
        assert!(got.windows(msg.len()).any(|w| w == msg));
        drop(relay);
    }

    #[test]
    fn pts_names_do_not_mix() {
        let mut handles = Vec::new();
        for t in 0..8u8 {
            handles.push(std::thread::spawn(move || {
                for r in 0..20u8 {
                    let master = open_pty_master().unwrap();
                    let path = pts_name(master.as_raw_fd()).unwrap();
                    let slave = open_pty_slave(&path).unwrap();
                    set_nonblock(master.as_raw_fd()).unwrap();
                    set_nonblock(slave.as_raw_fd()).unwrap();
                    let msg = [b'a' + t, b'A' + r, b'-', b'.'];
                    write_all(slave.as_raw_fd(), &msg);
                    let got = read_n(master.as_raw_fd(), 4, Duration::from_secs(5));
                    assert_eq!(got, msg, "thread {} round {}", t, r);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
    }
}
