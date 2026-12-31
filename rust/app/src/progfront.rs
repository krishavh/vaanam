use std::os::fd::{AsRawFd, BorrowedFd};

use crate::progkeys::Front;

/// The process group in front and the group of the first shell of this terminal (`fd` = the master of its pty).
/// libc::tcgetpgrp and libc::tcgetsid; an error or a number < 1 gives 0.
pub fn front(fd: BorrowedFd<'_>) -> Front {
    let raw = fd.as_raw_fd();
    // SAFETY: tcgetpgrp only reads the terminal state for the given descriptor.
    let group = unsafe { libc::tcgetpgrp(raw) };
    // SAFETY: tcgetsid only reads the session id for the given terminal descriptor.
    let shell = unsafe { libc::tcgetsid(raw) };
    Front {
        group: if group > 0 { group } else { 0 },
        shell: if shell > 0 { shell } else { 0 },
    }
}

/// Is a process of this group still there? kill(-group, 0): 0 = yes; an error other than ESRCH (for example EPERM) = yes. group <= 1 = yes (we know nothing). Never sends a real signal.
pub fn alive(group: i32) -> bool {
    if group <= 1 {
        return true;
    }
    // SAFETY: kill with signal 0 only checks for the existence of the process group.
    let rc = unsafe { libc::kill(-group, 0) };
    if rc == 0 {
        return true;
    }
    let err = std::io::Error::last_os_error();
    err.raw_os_error() != Some(libc::ESRCH)
}

/// Size of a terminal: rows, columns, width and height in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
    pub width: u16,
    pub height: u16,
}

/// TIOCGWINSZ of `fd`; None on an error or when rows or cols is 0.
pub fn size(fd: BorrowedFd<'_>) -> Option<Size> {
    // SAFETY: winsize is a plain C struct; zeroed is a valid initial value.
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: ioctl writes the terminal size into the provided winsize struct.
    let rc = unsafe { libc::ioctl(fd.as_raw_fd(), libc::TIOCGWINSZ as _, &mut ws) };
    if rc != 0 {
        return None;
    }
    if ws.ws_row == 0 || ws.ws_col == 0 {
        return None;
    }
    Some(Size {
        rows: ws.ws_row,
        cols: ws.ws_col,
        width: ws.ws_xpixel,
        height: ws.ws_ypixel,
    })
}

/// Answer to `CSI 16 t`: `ESC [ 6 ; HEIGHT ; WIDTH t`, the size of one cell = height / rows, width / cols. Empty when a pixel number is 0 or a cell would be 0.
pub fn cell_answer(size: Size) -> Vec<u8> {
    if size.rows == 0 || size.cols == 0 || size.width == 0 || size.height == 0 {
        return Vec::new();
    }
    let cell_h = size.height / size.rows;
    let cell_w = size.width / size.cols;
    if cell_h == 0 || cell_w == 0 {
        return Vec::new();
    }
    format!("\x1b[6;{};{}t", cell_h, cell_w).into_bytes()
}

/// News of the window size (mode 2048): `ESC [ 48 ; ROWS ; COLS ; HEIGHT ; WIDTH t`.
pub fn news(size: Size) -> Vec<u8> {
    format!(
        "\x1b[48;{};{};{};{}t",
        size.rows, size.cols, size.height, size.width
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::os::fd::AsFd;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    #[test]
    fn cell_answer_and_news() {
        let s = Size {
            rows: 24,
            cols: 80,
            width: 800,
            height: 480,
        };
        assert_eq!(cell_answer(s), b"\x1b[6;20;10t");
        assert_eq!(news(s), b"\x1b[48;24;80;480;800t");

        let zero_width = Size {
            rows: 24,
            cols: 80,
            width: 0,
            height: 480,
        };
        assert!(cell_answer(zero_width).is_empty());
    }

    #[test]
    fn alive_own_group_and_zero() {
        // SAFETY: getpgrp has no preconditions and returns the caller's process group.
        let own = unsafe { libc::getpgrp() };
        assert!(alive(own));
        assert!(alive(0));
    }

    #[test]
    fn alive_child_in_own_group() {
        let mut child = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .expect("spawn sleep");
        let pid = child.id() as i32;
        assert!(alive(pid));
        let _ = child.kill();
        let _ = child.wait();
        assert!(!alive(pid));
    }

    #[test]
    fn front_and_size_of_non_terminal() {
        let file = File::open("/dev/null").expect("open /dev/null");
        let fd = file.as_fd();
        assert_eq!(front(fd), Front::default());
        assert_eq!(size(fd), None);
    }
}
