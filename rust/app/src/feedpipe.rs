//! The queue between the relay thread and the main thread: the relay pushes
//! bytes, the main thread takes them in order. A held handle is closed only
//! when the main thread has taken everything.

use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard};

/// So many bytes may wait before the relay stops reading the program.
pub const ROOM: usize = 4 * 1024 * 1024;

struct State {
    queue: Vec<u8>,
    waiting_for_room: bool,
    ended: bool,
    hold: Option<OwnedFd>,
    dead: bool,
}

struct Inner {
    state: Mutex<State>,
    wake: Box<dyn Fn() + Send + Sync>,
    notify: Box<dyn Fn() + Send + Sync>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The end in the relay thread.
pub struct FeedPipe {
    inner: Arc<Inner>,
}

/// The end in the main thread. Dropping it: the pipe is dead, the queue and the held handle are thrown away.
pub struct FeedEnd {
    inner: Arc<Inner>,
}

/// `wake`: called when `room()` had said false and `take` made room, and when the FeedEnd is dropped.
/// `notify`: called when the queue was empty and got bytes, and by `finish`.
/// Both are called without the lock and must be cheap.
pub fn pair(
    wake: Box<dyn Fn() + Send + Sync>,
    notify: Box<dyn Fn() + Send + Sync>,
) -> (FeedPipe, FeedEnd) {
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            queue: Vec::new(),
            waiting_for_room: false,
            ended: false,
            hold: None,
            dead: false,
        }),
        wake,
        notify,
    });
    (
        FeedPipe {
            inner: Arc::clone(&inner),
        },
        FeedEnd { inner },
    )
}

impl FeedPipe {
    /// Takes all bytes of `data` (leaves it empty). Never blocks. Dead: the bytes are thrown away.
    pub fn push(&self, data: &mut Vec<u8>) {
        if data.is_empty() {
            return;
        }
        let mut notify = false;
        {
            let mut st = self.inner.lock();
            if st.dead {
                data.clear();
                return;
            }
            if st.queue.is_empty() {
                std::mem::swap(&mut st.queue, data);
                notify = true;
            } else {
                st.queue.append(data);
            }
        }
        if notify {
            (self.inner.notify)();
        }
    }

    /// True while less than ROOM bytes wait. When it gives false, `wake` is called later.
    pub fn room(&self) -> bool {
        let mut st = self.inner.lock();
        if st.dead {
            return false;
        }
        if st.queue.len() < ROOM {
            true
        } else {
            st.waiting_for_room = true;
            false
        }
    }

    pub fn dead(&self) -> bool {
        self.inner.lock().dead
    }

    /// No more bytes come. `hold` (the last handle of the second pty) is closed when the main thread
    /// has taken everything: only then VTE sees the end.
    pub fn finish(self, hold: OwnedFd) {
        let mut notify = false;
        let mut drop_hold = None;
        {
            let mut st = self.inner.lock();
            if st.dead {
                drop_hold = Some(hold);
            } else {
                st.ended = true;
                st.hold = Some(hold);
                notify = true;
            }
        }
        drop(drop_hold);
        if notify {
            (self.inner.notify)();
        }
    }
}

impl FeedEnd {
    /// At most `max` bytes from the front, in order (empty when nothing waits).
    /// When the queue is empty after `finish`, the held handle is closed here, in the call that
    /// finds the queue EMPTY (not in the one that takes the last bytes).
    pub fn take(&self, max: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut do_wake = false;
        let mut drop_hold = None;
        {
            let mut st = self.inner.lock();
            if st.queue.is_empty() {
                if st.ended && st.hold.is_some() {
                    drop_hold = st.hold.take();
                }
            } else if max > 0 {
                let len = st.queue.len();
                if max >= len {
                    out = std::mem::take(&mut st.queue);
                } else {
                    let mut rest = st.queue.split_off(max);
                    std::mem::swap(&mut st.queue, &mut rest);
                    out = rest;
                }
            }
            if st.waiting_for_room && st.queue.len() < ROOM {
                st.waiting_for_room = false;
                do_wake = true;
            }
        }
        drop(drop_hold);
        if do_wake {
            (self.inner.wake)();
        }
        out
    }

    /// Bytes wait, or `finish` came and the handle is still held.
    pub fn more(&self) -> bool {
        let st = self.inner.lock();
        !st.queue.is_empty() || (st.ended && st.hold.is_some())
    }

    /// Bytes wait in the queue (the held handle is not counted).
    pub fn has_bytes(&self) -> bool {
        let st = self.inner.lock();
        !st.queue.is_empty()
    }
}

impl Drop for FeedEnd {
    fn drop(&mut self) {
        let drop_hold;
        {
            let mut st = self.inner.lock();
            st.dead = true;
            st.queue.clear();
            drop_hold = st.hold.take();
            st.waiting_for_room = false;
        }
        drop(drop_hold);
        (self.inner.wake)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn noop_pair() -> (FeedPipe, FeedEnd) {
        pair(Box::new(|| {}), Box::new(|| {}))
    }

    #[test]
    fn order_over_many_pushes_and_takes() {
        let (pipe, end) = noop_pair();
        let data: Vec<u8> = (0..2_000_000).map(|i| (i % 251) as u8).collect();
        let mut pos = 0usize;
        let push_sizes = [1usize, 7, 64, 1000, 4096, 13];
        let mut pi = 0usize;
        while pos < data.len() {
            let n = push_sizes[pi % push_sizes.len()].min(data.len() - pos);
            pi += 1;
            let mut chunk = data[pos..pos + n].to_vec();
            pipe.push(&mut chunk);
            assert!(chunk.is_empty());
            pos += n;
        }
        let mut got = Vec::with_capacity(data.len());
        let take_sizes = [3usize, 11, 512, 8192, 1];
        let mut ti = 0usize;
        loop {
            let n = take_sizes[ti % take_sizes.len()];
            ti += 1;
            let part = end.take(n);
            if part.is_empty() {
                break;
            }
            got.extend_from_slice(&part);
        }
        assert_eq!(got, data);
    }

    #[test]
    fn notify_only_when_queue_was_empty() {
        let count = Arc::new(AtomicUsize::new(0));
        let c = Arc::clone(&count);
        let (pipe, end) = pair(
            Box::new(|| {}),
            Box::new(move || {
                c.fetch_add(1, Ordering::SeqCst);
            }),
        );
        let mut a = vec![1u8, 2, 3];
        pipe.push(&mut a);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let mut b = vec![4u8, 5];
        pipe.push(&mut b);
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let _ = end.take(10);
        let mut c2 = vec![6u8];
        pipe.push(&mut c2);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        let mut empty = Vec::new();
        pipe.push(&mut empty);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn room_false_at_room_and_wake_after_take() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let w = Arc::clone(&wakes);
        let (pipe, end) = pair(
            Box::new(move || {
                w.fetch_add(1, Ordering::SeqCst);
            }),
            Box::new(|| {}),
        );
        let mut data = vec![0u8; ROOM];
        pipe.push(&mut data);
        assert!(!pipe.room());
        assert_eq!(wakes.load(Ordering::SeqCst), 0);
        let _ = end.take(1);
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        assert!(pipe.room());
    }

    #[test]
    fn finish_closes_hold_only_on_empty_take() {
        let (pipe, end) = noop_pair();
        let mut data = vec![7u8; 10];
        pipe.push(&mut data);
        let (mut reader, writer) = UnixStream::pair().expect("pair");
        reader
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("timeout");
        let hold: OwnedFd = writer.into();
        pipe.finish(hold);
        assert!(end.more());
        let first = end.take(10);
        assert_eq!(first.len(), 10);
        assert!(end.more());
        let mut buf = [0u8; 1];
        match reader.read(&mut buf) {
            Ok(0) => panic!("closed too early"),
            Ok(_) => panic!("unexpected byte"),
            Err(e) => {
                let kind = e.kind();
                assert!(
                    kind == io::ErrorKind::WouldBlock || kind == io::ErrorKind::TimedOut,
                    "unexpected error: {e}"
                );
            }
        }
        let second = end.take(10);
        assert!(second.is_empty());
        assert!(!end.more());
        let n = reader.read(&mut buf).expect("eof");
        assert_eq!(n, 0);
    }

    #[test]
    fn feed_end_drop_marks_dead_and_wakes() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let w = Arc::clone(&wakes);
        let (pipe, end) = pair(
            Box::new(move || {
                w.fetch_add(1, Ordering::SeqCst);
            }),
            Box::new(|| {}),
        );
        let mut data = vec![1u8, 2, 3];
        pipe.push(&mut data);
        drop(end);
        assert!(pipe.dead());
        assert_eq!(wakes.load(Ordering::SeqCst), 1);
        let mut more = vec![4u8, 5];
        pipe.push(&mut more);
        assert!(more.is_empty());
        assert!(!pipe.room());
    }

    #[test]
    fn more_reports_queue_and_held_handle() {
        let (pipe, end) = noop_pair();
        assert!(!end.more());
        let mut data = vec![1u8];
        pipe.push(&mut data);
        assert!(end.more());
        let _ = end.take(1);
        assert!(!end.more());
        let (mut reader, writer) = UnixStream::pair().expect("pair");
        reader
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("timeout");
        let hold: OwnedFd = writer.into();
        pipe.finish(hold);
        assert!(end.more());
        let _ = end.take(1);
        assert!(!end.more());
        let mut buf = [0u8; 1];
        let n = reader.read(&mut buf).expect("eof");
        assert_eq!(n, 0);
    }
}
