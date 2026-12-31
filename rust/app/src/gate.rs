//! Pure middle of the relay: what goes to VTE, what goes to the program, and when to wait
//! for a picture. No I/O, no threads, no GTK: time comes in as `now: Instant`.
//!
//! The program's output goes through a `Scanner`, which cuts sequences out and gives events
//! with their position. A picture belongs to the cursor position at the moment when it comes.
//! Only VTE knows that position, and it works later. So at a picture the gate closes: VTE gets
//! everything before it and then a marker termprop; when VTE reports the termprop, it worked
//! through all of that; the window places the picture and says `go`; the rest follows.

use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use crate::progscan::{Event, Scanner, Take};
use crate::shellint;

/// What the callback wants after an event: `send` = input for the program (empty = nothing),
/// `wait` = stop here until the window calls `go`.
#[derive(Debug, Default)]
pub struct Reply {
    pub send: Vec<u8>,
    pub wait: bool,
}

pub type OnEvent = Box<dyn FnMut(Event) -> Reply + Send>;

pub const WAIT_LIMIT: Duration = Duration::from_millis(1500);
pub const SYNC_LIMIT: Duration = Duration::from_millis(150);
pub const FREEZE: u64 = 1 << 40;

const SEND_LIMIT: usize = 64 * 1024;
const FRAME_MAX: usize = 4 * 1024 * 1024;
const FREEZE_WAIT: Duration = Duration::from_millis(100);
const RECENT_MAX: usize = 4096;

/// The marker termprop that tells the window that VTE worked through the bytes before a picture.
pub fn marker(number: u64) -> Vec<u8> {
    format!("\x1b]666;{}={}\x1b\\", shellint::PROP_WAIT, number).into_bytes()
}

struct Wait {
    number: u64,
    until: Option<Instant>,
}

struct Frame {
    buf: Vec<u8>,
    until: Instant,
}

pub struct Gate {
    scanner: Scanner,
    on_event: OnEvent,
    later: Vec<u8>,
    later_events: VecDeque<(usize, Event)>,
    wait: Option<Wait>,
    count: u64,
    broken: bool,
    take: Take,
    frame: Option<Frame>,
    freezing: Option<Instant>,
    forced: bool,
    recent: Vec<u8>,
    raw: Vec<u8>,
}

impl Gate {
    pub fn new(take: Take, on_event: OnEvent) -> Gate {
        Gate {
            scanner: Scanner::new(take),
            on_event,
            later: Vec::new(),
            later_events: VecDeque::new(),
            wait: None,
            count: 0,
            broken: false,
            take,
            frame: None,
            freezing: None,
            forced: false,
            recent: Vec::new(),
            raw: Vec::new(),
        }
    }

    pub fn set_take(&mut self, take: Take) {
        self.take = take;
        self.scanner.set_take(take);
    }

    /// True: the relay may read more from the program. False: a picture waits.
    pub fn open(&self) -> bool {
        self.wait.is_none()
    }

    /// Output of the program. Appends to `to_vte` and `to_program`. Only called while `open()`;
    /// when it is called while closed the bytes wait behind the others.
    pub fn output(
        &mut self,
        data: &[u8],
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        if self.broken {
            if !self.later.is_empty() {
                let later = std::mem::take(&mut self.later);
                self.append_vte(to_vte, &later);
            }
            if !self.raw.is_empty() {
                let raw = std::mem::take(&mut self.raw);
                self.append_vte(to_vte, &raw);
            }
            self.append_vte(to_vte, data);
            return;
        }
        if !self.open() {
            self.raw.extend_from_slice(data);
            return;
        }

        let frame_open = self.frame.is_some();
        let old_vte_len = to_vte.len();
        let old_frame_len = self.frame.as_ref().map(|f| f.buf.len()).unwrap_or(0);
        let mut events = Vec::new();
        let fed = if frame_open {
            if let Some(frame) = self.frame.as_mut() {
                catch_unwind(AssertUnwindSafe(|| {
                    self.scanner.feed(data, &mut frame.buf, &mut events);
                }))
            } else {
                Ok(())
            }
        } else {
            catch_unwind(AssertUnwindSafe(|| {
                self.scanner.feed(data, to_vte, &mut events);
            }))
        };
        if fed.is_err() {
            self.report_broken("scanner");
            if frame_open {
                if let Some(frame) = self.frame.as_mut() {
                    frame.buf.truncate(old_frame_len);
                }
                self.give_frame_out(to_vte);
            } else {
                to_vte.truncate(old_vte_len);
            }
            self.append_vte(to_vte, data);
            return;
        }
        if !frame_open && to_vte.len() > old_vte_len {
            self.append_recent(&to_vte[old_vte_len..]);
        }
        if events.is_empty() {
            if let Some(frame) = self.frame.as_ref() {
                if frame.buf.len() > FRAME_MAX {
                    self.give_frame_out(to_vte);
                }
            }
            self.check_freezing(now, old_vte_len, to_vte, to_program);
            return;
        }
        let queue: VecDeque<(usize, Event)> = events.into_iter().collect();
        self.run_events(queue, now, to_vte, to_program);
        self.check_freezing(now, old_vte_len, to_vte, to_program);
    }

    /// Bytes that VTE sends to the program: keys, pastes.
    pub fn input(&mut self, data: &[u8], to_program: &mut Vec<u8>) {
        self.send_to_program(data, to_program);
    }

    /// The relay itself has news (a new size).
    pub fn tell(&mut self, event: Event, to_program: &mut Vec<u8>) {
        if self.broken {
            return;
        }
        if let Some(reply) = self.call_event(event) {
            self.send_reply(&reply.send, to_program);
        }
    }

    /// The window placed the picture of wait `number`: `bytes` go to VTE first, then the rest.
    /// Another number, or no wait: ignored.
    pub fn go(
        &mut self,
        number: u64,
        bytes: &[u8],
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        let ok = match self.wait.as_ref() {
            Some(wait) => wait.number == number,
            None => false,
        };
        if !ok {
            return;
        }
        self.open_again(bytes, now, to_vte, to_program);
        self.drain_raw(now, to_vte, to_program);
    }

    /// Stop at a clean place before the tab moves to another window.
    pub fn freeze(
        &mut self,
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        let stopped = match self.wait.as_ref() {
            Some(wait) => wait.number >= FREEZE,
            None => false,
        };
        if stopped || self.freezing.is_some() {
            return;
        }
        self.clear_way(now, to_vte, to_program);
        if crate::seqcut::cut(&self.recent) == self.recent.len() {
            self.stop_now(to_vte);
        } else {
            self.freezing = Some(now + FREEZE_WAIT);
        }
    }

    /// The tab is back: go on after a stop.
    pub fn thaw(
        &mut self,
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        let stopped = match self.wait.as_ref() {
            Some(wait) => wait.number >= FREEZE,
            None => false,
        };
        if stopped {
            if self.forced {
                self.later.clear();
                self.later_events.clear();
            }
            self.open_again(b"", now, to_vte, to_program);
            self.drain_raw(now, to_vte, to_program);
        }
        self.freezing = None;
        self.forced = false;
    }

    /// The bytes that another gate must get as its first `output`.
    pub fn leave(&mut self) -> Vec<u8> {
        let mut v = Vec::new();
        if let Some(frame) = self.frame.take() {
            v.extend_from_slice(&frame.buf);
        }
        v.extend_from_slice(&self.later);
        self.later.clear();
        self.later_events.clear();
        v.extend_from_slice(&self.scanner.unfinished());
        v.extend_from_slice(&self.raw);
        self.raw.clear();
        self.wait = None;
        self.freezing = None;
        self.forced = false;
        self.recent.clear();
        v
    }

    /// Call it when `deadline()` is over (or at any time).
    pub fn tick(
        &mut self,
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        let expired = match self.wait.as_ref() {
            Some(wait) => match wait.until {
                Some(until) => until <= now,
                None => false,
            },
            None => false,
        };
        if expired {
            self.open_again(b"", now, to_vte, to_program);
            self.drain_raw(now, to_vte, to_program);
        }
        if let Some(frame) = self.frame.as_ref() {
            if frame.until <= now {
                self.give_frame_out(to_vte);
            }
        }
        if let Some(until) = self.freezing {
            if until <= now {
                self.clear_way(now, to_vte, to_program);
                let cut = crate::seqcut::cut(&self.recent);
                let tail = self.recent[cut..].to_vec();
                self.later = tail;
                self.later_events.clear();
                self.stop_now(to_vte);
                self.forced = true;
            }
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        let mut d: Option<Instant> = None;
        if let Some(wait) = self.wait.as_ref() {
            if let Some(until) = wait.until {
                d = Some(match d {
                    Some(cur) => cur.min(until),
                    None => until,
                });
            }
        }
        if let Some(frame) = self.frame.as_ref() {
            d = Some(match d {
                Some(cur) => cur.min(frame.until),
                None => frame.until,
            });
        }
        if let Some(until) = self.freezing {
            d = Some(match d {
                Some(cur) => cur.min(until),
                None => until,
            });
        }
        d
    }

    /// The program ended: everything that waits goes to VTE, no more markers.
    pub fn finish(&mut self, to_vte: &mut Vec<u8>) {
        if self.frame.is_some() {
            self.give_frame_out(to_vte);
        }
        if self.forced {
            self.later.clear();
        } else if !self.later.is_empty() {
            let later = std::mem::take(&mut self.later);
            self.append_vte(to_vte, &later);
        }
        if !self.raw.is_empty() {
            let raw = std::mem::take(&mut self.raw);
            let old_len = to_vte.len();
            let mut events = Vec::new();
            let fed = catch_unwind(AssertUnwindSafe(|| {
                self.scanner.feed(&raw, to_vte, &mut events);
            }));
            if fed.is_err() {
                self.report_broken("scanner");
                to_vte.truncate(old_len);
                self.append_vte(to_vte, &raw);
            } else if to_vte.len() > old_len {
                self.append_recent(&to_vte[old_len..]);
            }
        }
        let old_len = to_vte.len();
        let finished = catch_unwind(AssertUnwindSafe(|| {
            self.scanner.finish(to_vte);
        }));
        if finished.is_err() {
            self.report_broken("scanner");
            to_vte.truncate(old_len);
        } else if to_vte.len() > old_len {
            self.append_recent(&to_vte[old_len..]);
        }
        self.later_events.clear();
        self.wait = None;
        self.freezing = None;
        self.forced = false;
    }

    fn open_again(
        &mut self,
        first: &[u8],
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        self.wait = None;
        to_vte.extend_from_slice(first);
        if !self.later.is_empty() || !self.later_events.is_empty() {
            let base = to_vte.len();
            let later = std::mem::take(&mut self.later);
            self.append_vte(to_vte, &later);
            let mut events = VecDeque::new();
            while let Some((pos, event)) = self.later_events.pop_front() {
                events.push_back((base + pos, event));
            }
            if !events.is_empty() {
                self.run_events(events, now, to_vte, to_program);
            }
        }
    }

    fn drain_raw(&mut self, now: Instant, to_vte: &mut Vec<u8>, to_program: &mut Vec<u8>) {
        while self.open() && !self.raw.is_empty() {
            let raw = std::mem::take(&mut self.raw);
            self.output(&raw, now, to_vte, to_program);
        }
    }

    fn run_events(
        &mut self,
        mut events: VecDeque<(usize, Event)>,
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        while let Some((mut pos, event)) = events.pop_front() {
            if self.broken {
                if self.frame.is_some() {
                    self.give_frame_out(to_vte);
                }
                return;
            }
            match event {
                Event::Sync(true) => {
                    if self.frame.is_none() {
                        let cut = pos.min(to_vte.len());
                        let tail = to_vte.split_off(cut);
                        self.frame = Some(Frame {
                            buf: tail,
                            until: now + SYNC_LIMIT,
                        });
                        for (p, _) in events.iter_mut() {
                            *p = p.saturating_sub(cut);
                        }
                    }
                    continue;
                }
                Event::Sync(false) => {
                    if self.frame.is_some() {
                        let base = to_vte.len();
                        self.give_frame_out(to_vte);
                        for (p, _) in events.iter_mut() {
                            *p = p.saturating_add(base);
                        }
                    }
                    continue;
                }
                Event::AskSync => {
                    let ans: &[u8] = if self.frame.is_some() {
                        b"\x1b[?2026;1$y"
                    } else {
                        b"\x1b[?2026;2$y"
                    };
                    self.send_reply(ans, to_program);
                    continue;
                }
                _ => {}
            }
            let reply = self.call_event(event);
            let reply = match reply {
                Some(reply) => reply,
                None => {
                    if self.frame.is_some() {
                        self.give_frame_out(to_vte);
                    }
                    return;
                }
            };
            self.send_reply(&reply.send, to_program);
            if reply.wait {
                if self.frame.is_some() {
                    let base = to_vte.len();
                    self.give_frame_out(to_vte);
                    pos = pos.saturating_add(base);
                    for (p, _) in events.iter_mut() {
                        *p = p.saturating_add(base);
                    }
                }
                let cut = pos.min(to_vte.len());
                let tail = to_vte.split_off(cut);
                self.later = tail;
                self.later_events.clear();
                while let Some((p, ev)) = events.pop_front() {
                    self.later_events.push_back((p.saturating_sub(cut), ev));
                }
                self.count = self.count.saturating_add(1);
                to_vte.extend_from_slice(&marker(self.count));
                self.wait = Some(Wait {
                    number: self.count,
                    until: Some(now + WAIT_LIMIT),
                });
                return;
            }
        }
        if let Some(frame) = self.frame.as_ref() {
            if frame.buf.len() > FRAME_MAX {
                self.give_frame_out(to_vte);
            }
        }
    }

    fn call_event(&mut self, event: Event) -> Option<Reply> {
        if self.broken {
            return None;
        }
        let result = catch_unwind(AssertUnwindSafe(|| (self.on_event)(event)));
        match result {
            Ok(reply) => Some(reply),
            Err(_) => {
                self.report_broken("callback");
                None
            }
        }
    }

    fn send_to_program(&self, data: &[u8], to_program: &mut Vec<u8>) {
        if data.is_empty() {
            return;
        }
        let changed = better_answer(data, self.take.pictures, self.take.clipboard);
        match changed {
            Some(bytes) => to_program.extend_from_slice(&bytes),
            None => to_program.extend_from_slice(data),
        }
    }

    fn send_reply(&self, data: &[u8], to_program: &mut Vec<u8>) {
        if data.is_empty() || to_program.len() > SEND_LIMIT {
            return;
        }
        to_program.extend_from_slice(data);
    }

    fn report_broken(&mut self, where_: &str) {
        if !self.broken {
            self.broken = true;
            eprintln!("gate: {} panicked; passing output through", where_);
        }
    }

    fn append_recent(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if bytes.len() >= RECENT_MAX {
            self.recent.clear();
            self.recent
                .extend_from_slice(&bytes[bytes.len() - RECENT_MAX..]);
            return;
        }
        let over = self.recent.len() + bytes.len();
        if over > RECENT_MAX {
            let drop = over - RECENT_MAX;
            self.recent.drain(..drop);
        }
        self.recent.extend_from_slice(bytes);
    }

    fn append_vte(&mut self, to_vte: &mut Vec<u8>, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        to_vte.extend_from_slice(bytes);
        self.append_recent(bytes);
    }

    fn give_frame_out(&mut self, to_vte: &mut Vec<u8>) {
        if let Some(frame) = self.frame.take() {
            self.append_vte(to_vte, &frame.buf);
        }
    }

    fn stop_now(&mut self, to_vte: &mut Vec<u8>) {
        self.count = self.count.saturating_add(1);
        let number = FREEZE.saturating_add(self.count);
        to_vte.extend_from_slice(&marker(number));
        self.wait = Some(Wait {
            number,
            until: None,
        });
        self.freezing = None;
        self.forced = false;
    }

    fn clear_way(
        &mut self,
        now: Instant,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        let mut rounds = 0usize;
        while rounds < 64 {
            rounds += 1;
            let picture_wait = match self.wait.as_ref() {
                Some(wait) => wait.number < FREEZE,
                None => false,
            };
            if picture_wait {
                self.open_again(b"", now, to_vte, to_program);
                self.drain_raw(now, to_vte, to_program);
                continue;
            }
            if self.frame.is_some() {
                self.give_frame_out(to_vte);
                continue;
            }
            break;
        }
    }

    fn check_freezing(
        &mut self,
        now: Instant,
        old_vte_len: usize,
        to_vte: &mut Vec<u8>,
        to_program: &mut Vec<u8>,
    ) {
        if self.freezing.is_none() {
            return;
        }
        self.clear_way(now, to_vte, to_program);
        if self.wait.is_some() {
            return;
        }
        let appended = to_vte.len().saturating_sub(old_vte_len);
        let cut = crate::seqcut::cut(&self.recent);
        let unfinished = self.recent.len().saturating_sub(cut);
        if unfinished <= appended
            && to_vte.len() >= unfinished
            && self.recent.len() >= unfinished
            && to_vte[to_vte.len() - unfinished..]
                == self.recent[self.recent.len() - unfinished..]
        {
            let tail = to_vte.split_off(to_vte.len() - unfinished);
            let mut new_later = tail;
            new_later.extend_from_slice(&self.later);
            self.later = new_later;
            self.later_events.clear();
            self.stop_now(to_vte);
        }
    }
}

fn better_answer(data: &[u8], pictures: bool, clipboard: bool) -> Option<Vec<u8>> {
    if !pictures && !clipboard {
        return None;
    }
    let mut i = 0usize;
    while i + 4 < data.len() {
        if data[i] == 0x1b
            && data[i + 1] == b'['
            && data[i + 2] == b'?'
            && data[i + 3] == b'6'
            && data[i + 4].is_ascii_digit()
        {
            let mut j = i + 5;
            while j < data.len() && (data[j].is_ascii_digit() || data[j] == b';') {
                j += 1;
            }
            if j < data.len() && data[j] == b'c' {
                let params = &data[i + 3..j];
                let mut has4 = false;
                let mut has52 = false;
                for tok in params.split(|&b| b == b';') {
                    if tok == b"4" {
                        has4 = true;
                    }
                    if tok == b"52" {
                        has52 = true;
                    }
                }
                let need4 = pictures && !has4;
                let need52 = clipboard && !has52;
                if need4 || need52 {
                    let mut out = Vec::with_capacity(data.len() + 6);
                    out.extend_from_slice(&data[..j]);
                    if need4 {
                        out.extend_from_slice(b";4");
                    }
                    if need52 {
                        out.extend_from_slice(b";52");
                    }
                    out.extend_from_slice(&data[j..]);
                    return Some(out);
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn take_all() -> Take {
        Take {
            clipboard: true,
            notes: true,
            keys: true,
            pictures: true,
            sync: true,
        }
    }

    fn make_gate() -> (Gate, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let cb: OnEvent = Box::new(move |ev| {
            let name = match &ev {
                Event::Clipboard(_) => "clip".to_string(),
                Event::Note(n, _) => format!("note{}", n),
                Event::KeysAsk => "ask".to_string(),
                Event::KeysPush(n) => format!("push{}", n),
                Event::KeysPop(n) => format!("pop{}", n),
                Event::KeysSet(a, b) => format!("set{}:{}", a, b),
                Event::Screen(b) => format!("screen{}", b),
                Event::Reset => "reset".to_string(),
                Event::Erase(n) => format!("erase{}", n),
                Event::EraseHome => "erasehome".to_string(),
                Event::Kitty(_) => "kitty".to_string(),
                Event::Sixel(_) => "sixel".to_string(),
                Event::File(_) => "file".to_string(),
                Event::TooLong(s) => format!("long{}", s),
                Event::Sync(b) => format!("sync{}", b),
                Event::AskSync => "asksync".to_string(),
                Event::AskCell => "askcell".to_string(),
                Event::News(b) => format!("news:{}", b),
                Event::AskNews => "asknews".to_string(),
                Event::Sized => "sized".to_string(),
            };
            if let Ok(mut v) = seen2.lock() {
                v.push(name);
            }
            match ev {
                Event::KeysAsk => Reply {
                    send: b"K".to_vec(),
                    wait: false,
                },
                Event::Sixel(_) => Reply {
                    send: Vec::new(),
                    wait: true,
                },
                _ => Reply::default(),
            }
        });
        (Gate::new(take_all(), cb), seen)
    }

    fn sixel() -> Vec<u8> {
        b"\x1bPq#0;2;0;0;0#0~~\x1b\\".to_vec()
    }

    #[test]
    fn text_sixel_rest() {
        let (mut g, seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"hello".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"world");
        g.output(&out, now, &mut vte, &mut prog);
        let mut want = b"hello".to_vec();
        want.extend_from_slice(&marker(1));
        assert_eq!(vte, want);
        assert!(!g.open());
        assert_eq!(seen.lock().unwrap().as_slice(), &["sixel".to_string()]);

        g.go(1, b"\n\n", now, &mut vte, &mut prog);
        let mut want = b"hello".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"\n\nworld");
        assert_eq!(vte, want);
        assert!(g.open());
    }

    #[test]
    fn two_pictures_and_order() {
        let (mut g, seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"a".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"b");
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"c");
        g.output(&out, now, &mut vte, &mut prog);
        let mut want = b"a".to_vec();
        want.extend_from_slice(&marker(1));
        assert_eq!(vte, want);
        assert!(!g.open());
        g.go(1, b"", now, &mut vte, &mut prog);
        let mut want = b"a".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"b");
        want.extend_from_slice(&marker(2));
        assert_eq!(vte, want);
        assert!(!g.open());
        g.go(2, b"", now, &mut vte, &mut prog);
        let mut want = b"a".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"b");
        want.extend_from_slice(&marker(2));
        want.extend_from_slice(b"c");
        assert_eq!(vte, want);
        assert!(g.open());
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["sixel".to_string(), "sixel".to_string()]
        );
    }

    #[test]
    fn keys_after_second_picture() {
        let (mut g, seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = Vec::new();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"x");
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"\x1b[?u");
        g.output(&out, now, &mut vte, &mut prog);
        let mut want = marker(1);
        assert_eq!(vte, want);
        g.go(1, b"", now, &mut vte, &mut prog);
        want.extend_from_slice(b"x");
        want.extend_from_slice(&marker(2));
        assert_eq!(vte, want);
        assert_eq!(prog, b"");
        g.go(2, b"", now, &mut vte, &mut prog);
        assert_eq!(vte, want);
        assert_eq!(prog, b"K");
        assert!(seen.lock().unwrap().iter().any(|s| s == "ask"));
    }

    #[test]
    fn timeout_goes_on() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"x".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"y");
        g.output(&out, now, &mut vte, &mut prog);
        assert!(!g.open());
        g.tick(now + WAIT_LIMIT, &mut vte, &mut prog);
        assert!(g.open());
        let mut want = b"x".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"y");
        assert_eq!(vte, want);
        let before = vte.len();
        g.go(1, b"!", now + WAIT_LIMIT, &mut vte, &mut prog);
        assert_eq!(vte.len(), before);
        assert_eq!(prog, b"");
    }

    #[test]
    fn go_twice_old() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"x".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"y");
        g.output(&out, now, &mut vte, &mut prog);
        g.go(1, b"!", now, &mut vte, &mut prog);
        g.go(1, b"!", now, &mut vte, &mut prog);
        g.go(99, b"!", now, &mut vte, &mut prog);
        let mut want = b"x".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"!y");
        assert_eq!(vte, want);
    }

    #[test]
    fn finish_while_closed() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"x".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"y");
        g.output(&out, now, &mut vte, &mut prog);
        g.finish(&mut vte);
        let mut want = b"x".to_vec();
        want.extend_from_slice(&marker(1));
        want.extend_from_slice(b"y");
        assert_eq!(vte, want);
    }

    #[test]
    fn finish_keeps_later_before_held() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = Vec::new();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"rest\x1b[?10");
        g.output(&out, now, &mut vte, &mut prog);
        assert!(!g.open());
        g.finish(&mut vte);
        let mut want = marker(1);
        want.extend_from_slice(b"rest\x1b[?10");
        assert_eq!(vte, want);
    }

    #[test]
    fn callback_panic() {
        let mut g = Gate::new(
            take_all(),
            Box::new(|_| -> Reply { panic!("boom") }),
        );
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"x".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"y");
        g.output(&out, now, &mut vte, &mut prog);
        assert!(g.open());
        assert_eq!(vte, b"xy");
        let before = vte.len();
        g.output(b"z", now, &mut vte, &mut prog);
        assert_eq!(vte.len(), before + 1);
    }

    #[test]
    fn better_answer_table() {
        let cases: &[(&[u8], bool, bool, Option<&[u8]>)] = &[
            (b"\x1b[?62;1c", true, false, Some(b"\x1b[?62;1;4c")),
            (b"\x1b[?62;1c", false, true, Some(b"\x1b[?62;1;52c")),
            (b"\x1b[?62;4c", true, false, None),
            (b"\x1b[?62;52c", false, true, None),
            (b"\x1b[?62;1c", true, true, Some(b"\x1b[?62;1;4;52c")),
            (b"abc", true, true, None),
            (b"\x1b[?6c", true, true, None),
        ];
        for (input, p, c, want) in cases {
            let got = better_answer(input, *p, *c);
            assert_eq!(got.as_deref(), *want);
        }
    }

    #[test]
    fn tell_sends_the_answer() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = Arc::clone(&seen);
        let cb: OnEvent = Box::new(move |ev| {
            if let Ok(mut v) = seen2.lock() {
                v.push(format!("{:?}", ev));
            }
            match ev {
                Event::Sized => Reply {
                    send: b"x".to_vec(),
                    wait: false,
                },
                _ => Reply::default(),
            }
        });
        let mut g = Gate::new(take_all(), cb);
        let mut prog = Vec::new();
        g.tell(Event::Sized, &mut prog);
        assert_eq!(prog, b"x");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn large_paste_is_not_cut() {
        let (mut g, _seen) = make_gate();
        let mut prog = Vec::new();
        let total = 300 * 1024;
        let data = vec![b'x'; total];
        g.input(&data, &mut prog);
        assert_eq!(prog.len(), total);
        assert!(prog.iter().all(|&b| b == b'x'));
    }

    fn strip_markers(vte: &[u8]) -> Vec<u8> {
        let prefix: &[u8] = b"\x1b]666;vte.ext.vaanam.wait=";
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < vte.len() {
            if vte[i..].starts_with(prefix) {
                let mut j = i + prefix.len();
                while j < vte.len() && vte[j] != 0x1b {
                    j += 1;
                }
                if j + 1 < vte.len() && vte[j] == 0x1b && vte[j + 1] == b'\\' {
                    i = j + 2;
                } else {
                    i = j;
                }
            } else {
                out.push(vte[i]);
                i += 1;
            }
        }
        out
    }

    #[test]
    fn frame_held_and_given_out() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"a\x1b[?2026hb\x1b[?2026lc", now, &mut vte, &mut prog);
        assert_eq!(vte, b"abc");
        assert!(g.open());
    }

    #[test]
    fn frame_timeout() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"a\x1b[?2026hb", now, &mut vte, &mut prog);
        assert_eq!(vte, b"a");
        g.tick(now + SYNC_LIMIT, &mut vte, &mut prog);
        assert_eq!(vte, b"ab");
        g.output(b"c", now + SYNC_LIMIT, &mut vte, &mut prog);
        assert_eq!(vte, b"abc");
    }

    #[test]
    fn ask_sync_answers() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"\x1b[?2026$p", now, &mut vte, &mut prog);
        assert_eq!(prog, b"\x1b[?2026;2$y");
        prog.clear();
        g.output(b"\x1b[?2026h\x1b[?2026$p", now, &mut vte, &mut prog);
        assert_eq!(prog, b"\x1b[?2026;1$y");
    }

    #[test]
    fn picture_inside_frame() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"a\x1b[?2026hb".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"c");
        g.output(&out, now, &mut vte, &mut prog);
        let mut want = b"ab".to_vec();
        want.extend_from_slice(&marker(1));
        assert_eq!(vte, want);
        assert!(!g.open());
    }

    #[test]
    fn note_inside_frame_reaches_callback() {
        let (mut g, seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"\x1b[?2026h\x1b]9;hi\x07", now, &mut vte, &mut prog);
        assert!(seen.lock().unwrap().iter().any(|s| s == "note9"));
    }

    #[test]
    fn frame_split_one_byte() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let input = b"a\x1b[?2026hb\x1b[?2026lc";
        for b in input {
            g.output(&[*b], now, &mut vte, &mut prog);
        }
        assert_eq!(vte, b"abc");
    }

    #[test]
    fn freeze_clean_place() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"abc", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        assert!(!g.open());
        assert!(vte.ends_with(&marker(FREEZE + 1)));
        assert!(g.leave().is_empty());
    }

    #[test]
    fn freeze_waits_for_clean_place() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"ab\x1b[38;2;1", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        assert!(g.open());
        g.output(b"2;3mcd\x1b[4", now, &mut vte, &mut prog);
        assert!(!g.open());
        assert!(vte.ends_with(&marker(FREEZE + 1)));
        assert_eq!(g.leave(), b"\x1b[4");
    }

    #[test]
    fn freeze_forced_by_tick() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"ab\x1b[38;2;1", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        g.tick(now + FREEZE_WAIT, &mut vte, &mut prog);
        assert!(!g.open());
        assert!(vte.ends_with(&marker(FREEZE + 1)));
        assert_eq!(g.leave(), b"\x1b[38;2;1");
    }

    #[test]
    fn thaw_goes_on() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"abc", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        g.thaw(now, &mut vte, &mut prog);
        assert!(g.open());
        g.output(b"d", now, &mut vte, &mut prog);
        assert_eq!(strip_markers(&vte), b"abcd");
    }

    #[test]
    fn freeze_in_a_picture_wait() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        let mut out = b"a".to_vec();
        out.extend_from_slice(&sixel());
        out.extend_from_slice(b"b");
        g.output(&out, now, &mut vte, &mut prog);
        assert!(!g.open());
        g.freeze(now, &mut vte, &mut prog);
        assert!(!g.open());
        assert_eq!(strip_markers(&vte), b"ab");
        let last = g.wait.as_ref().map(|w| w.number).unwrap_or(0);
        assert!(last >= FREEZE);
    }

    #[test]
    fn freeze_then_frame() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"ab\x1b[38;2;1", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        g.output(b";2;3mcd\x1b[?2026h ef", now, &mut vte, &mut prog);
        assert!(!g.open());
        let mut all = strip_markers(&vte);
        all.extend_from_slice(&g.leave());
        let mut want = b"ab".to_vec();
        want.extend_from_slice(b"\x1b[38;2;1;2;3mcd");
        want.extend_from_slice(b" ef");
        assert_eq!(all, want);
    }

    #[test]
    fn thaw_keeps_later() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"ab\x1b[3", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        g.output(b"1mcd\x1b[4", now, &mut vte, &mut prog);
        g.thaw(now, &mut vte, &mut prog);
        g.output(b"mx", now, &mut vte, &mut prog);
        assert_eq!(strip_markers(&vte), b"ab\x1b[31mcd\x1b[4mx");
    }

    #[test]
    fn freeze_after_long_note() {
        let (mut g, _seen) = make_gate();
        let now = Instant::now();
        let mut vte = Vec::new();
        let mut prog = Vec::new();
        g.output(b"ab\x1b[38;2;1", now, &mut vte, &mut prog);
        g.freeze(now, &mut vte, &mut prog);
        let mut out = b";2;3m".to_vec();
        out.extend_from_slice(b"\x1b]9;");
        out.extend(std::iter::repeat(b'a').take(300));
        out.extend_from_slice(b"\x07z\x1b[");
        g.output(&out, now, &mut vte, &mut prog);
        assert!(!g.open());
        assert_eq!(g.leave(), b"\x1b[");
    }

    #[test]
    fn moves_lose_nothing() {
        let mut input = Vec::new();
        for i in 0..300 {
            if i % 13 == 0 {
                input.extend_from_slice(b"\x1b[?2026h");
            }
            input.extend_from_slice(format!("\x1b[31mline{}\x1b[0m \u{0b85}\u{1f600}\n", i).as_bytes());
            if i % 13 == 0 {
                input.extend_from_slice(b"\x1b[?2026l");
            }
            if i % 7 == 0 {
                input.extend_from_slice(b"\x1b]52;c;QQ==\x07");
            }
            if i % 11 == 0 {
                input.extend_from_slice(b"\x1b]9;hi\x07");
            }
            if i % 17 == 0 {
                input.extend_from_slice(&sixel());
            }
        }
        let (mut one, seen_one) = make_gate();
        let now = Instant::now();
        let mut vte_one = Vec::new();
        let mut prog_one = Vec::new();
        one.output(&input, now, &mut vte_one, &mut prog_one);
        while !one.open() {
            let n = one.wait.as_ref().map(|w| w.number).unwrap_or(0);
            if n >= FREEZE {
                break;
            }
            one.go(n, b"", now, &mut vte_one, &mut prog_one);
        }
        one.finish(&mut vte_one);

        let seen_all = Arc::new(Mutex::new(Vec::new()));
        let make = || -> Gate {
            let seen2 = Arc::clone(&seen_all);
            let cb: OnEvent = Box::new(move |ev| {
                let name = match &ev {
                    Event::Clipboard(_) => "clip".to_string(),
                    Event::Note(n, _) => format!("note{}", n),
                    Event::KeysAsk => "ask".to_string(),
                    Event::KeysPush(n) => format!("push{}", n),
                    Event::KeysPop(n) => format!("pop{}", n),
                    Event::KeysSet(a, b) => format!("set{}:{}", a, b),
                    Event::Screen(b) => format!("screen{}", b),
                    Event::Reset => "reset".to_string(),
                    Event::Erase(n) => format!("erase{}", n),
                    Event::EraseHome => "erasehome".to_string(),
                    Event::Kitty(_) => "kitty".to_string(),
                    Event::Sixel(_) => "sixel".to_string(),
                    Event::File(_) => "file".to_string(),
                    Event::TooLong(s) => format!("long{}", s),
                    Event::Sync(b) => format!("sync{}", b),
                    Event::AskSync => "asksync".to_string(),
                    Event::AskCell => "askcell".to_string(),
                    Event::News(b) => format!("news:{}", b),
                    Event::AskNews => "asknews".to_string(),
                    Event::Sized => "sized".to_string(),
                };
                if let Ok(mut v) = seen2.lock() {
                    v.push(name);
                }
                match ev {
                    Event::KeysAsk => Reply {
                        send: b"K".to_vec(),
                        wait: false,
                    },
                    Event::Sixel(_) => Reply {
                        send: Vec::new(),
                        wait: true,
                    },
                    _ => Reply::default(),
                }
            });
            Gate::new(take_all(), cb)
        };
        let mut g = make();
        let mut vte_all = Vec::new();
        let mut prog_all = Vec::new();
        let mut pos = 0usize;
        let mut piece = 0usize;
        let mut count = 0usize;
        while pos < input.len() {
            let step = 1 + (piece % 40);
            let end = (pos + step).min(input.len());
            g.output(&input[pos..end], now, &mut vte_all, &mut prog_all);
            while !g.open() {
                let n = g.wait.as_ref().map(|w| w.number).unwrap_or(0);
                if n >= FREEZE {
                    break;
                }
                g.go(n, b"", now, &mut vte_all, &mut prog_all);
            }
            pos = end;
            piece += 1;
            count += 1;
            if count % 7 == 0 {
                g.freeze(now, &mut vte_all, &mut prog_all);
                while g.open() && pos < input.len() {
                    let step = 1 + (piece % 40);
                    let end = (pos + step).min(input.len());
                    g.output(&input[pos..end], now, &mut vte_all, &mut prog_all);
                    while !g.open() {
                        let n = g.wait.as_ref().map(|w| w.number).unwrap_or(0);
                        if n >= FREEZE {
                            break;
                        }
                        g.go(n, b"", now, &mut vte_all, &mut prog_all);
                    }
                    pos = end;
                    piece += 1;
                }
                let bytes = g.leave();
                let mut ng = make();
                ng.output(&bytes, now, &mut vte_all, &mut prog_all);
                g = ng;
            }
        }
        g.finish(&mut vte_all);
        let strip = |v: &[u8]| -> Vec<u8> {
            let mut out = Vec::new();
            let mut i = 0usize;
            while i < v.len() {
                if v[i..].starts_with(b"\x1b]666;vte.ext.vaanam.wait=") {
                    let mut j = i + 26;
                    while j < v.len() && v[j] != 0x1b {
                        j += 1;
                    }
                    if j + 1 < v.len() && v[j] == 0x1b && v[j + 1] == b'\\' {
                        i = j + 2;
                    } else {
                        i = j;
                    }
                } else {
                    out.push(v[i]);
                    i += 1;
                }
            }
            out
        };
        assert_eq!(strip(&vte_all), strip(&vte_one));
        let filter = |v: &[String]| -> Vec<String> {
            v.iter()
                .filter(|s| {
                    !(s.starts_with("screen")
                        || s.as_str() == "reset"
                        || s.starts_with("erase"))
                })
                .cloned()
                .collect()
        };
        let a = filter(&seen_one.lock().unwrap());
        let b = filter(&seen_all.lock().unwrap());
        assert_eq!(a, b);
    }

    #[test]
    fn fuzz_rounds() {
        let mut seed: u32 = 0x1234_5678;
        let mut rng = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let sixel_bytes = sixel();
        let osc52: &[u8] = b"\x1b]52;c;QQ==\x07";
        for _ in 0..3000 {
            let (mut g, _seen) = make_gate();
            let now = Instant::now();
            let mut vte = Vec::new();
            let mut prog = Vec::new();
            let mut input = Vec::new();
            let mut expected = Vec::new();
            let pieces = 1 + (rng() % 6) as usize;
            for _ in 0..pieces {
                match rng() % 5 {
                    0 => {
                        input.extend_from_slice(b"text");
                        expected.extend_from_slice(b"text");
                    }
                    1 => {
                        input.extend_from_slice(b"\x1b[31m");
                        expected.extend_from_slice(b"\x1b[31m");
                    }
                    2 => {
                        input.extend_from_slice(&sixel_bytes);
                    }
                    3 => {
                        input.extend_from_slice(osc52);
                    }
                    _ => {
                        input.extend_from_slice(b"\x1b[2J");
                        expected.extend_from_slice(b"\x1b[2J");
                    }
                }
            }
            let mut pos = 0usize;
            while pos < input.len() {
                let step = 1 + (rng() as usize % 7);
                let end = (pos + step).min(input.len());
                g.output(&input[pos..end], now, &mut vte, &mut prog);
                if !g.open() {
                    match rng() % 3 {
                        0 => {
                            if let Some(w) = g.wait.as_ref() {
                                let n = w.number;
                                g.go(n, b"", now, &mut vte, &mut prog);
                            }
                        }
                        1 => {
                            g.go(9999, b"", now, &mut vte, &mut prog);
                            g.tick(now + WAIT_LIMIT, &mut vte, &mut prog);
                        }
                        _ => {
                            g.tick(now + WAIT_LIMIT, &mut vte, &mut prog);
                        }
                    }
                }
                pos = end;
                while !g.open() {
                    g.tick(now + WAIT_LIMIT, &mut vte, &mut prog);
                }
            }
            g.finish(&mut vte);
            assert!(g.open());
            let got = strip_markers(&vte);
            assert_eq!(got, expected);
            assert!(prog.is_empty());
        }
    }
}
