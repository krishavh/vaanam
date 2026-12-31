//! Know the row of every prompt from shell marks.
//! VTE reports marks only after it worked through a whole piece.
//! A prompt mark followed by a newline is cut before that newline.
//! A marker of our own is put there and VTE gets the rest after it.
//! The gate is pure: no GTK, no I/O, time is passed in.
//! A late marker or a missing one never blocks the window for ever.

use std::time::{Duration, Instant};

pub const PROP_ROW: &str = "vte.ext.vaanam.row";
pub const ROW_LIMIT: Duration = Duration::from_millis(300);

const PREFIX: &[u8] = b"\x1b]666;vte.ext.vaanam.";
const ESC: u8 = 0x1b;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Off,
    Fresh,
    Settled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Pre,
    Post,
    Prompt,
}

#[derive(Debug, PartialEq)]
pub struct Piece {
    pub feed: Vec<u8>,
    pub rest: Vec<u8>,
}

#[derive(Debug)]
struct Matcher {
    partial: Vec<u8>,
}

impl Matcher {
    fn new() -> Self {
        Self {
            partial: Vec::new(),
        }
    }

    fn is_idle(&self) -> bool {
        self.partial.is_empty()
    }

    fn reset(&mut self) {
        self.partial.clear();
    }

    fn feed(&mut self, b: u8) -> Option<Mark> {
        if self.partial.is_empty() {
            if b == ESC {
                self.partial.push(b);
            }
            return None;
        }

        self.partial.push(b);

        if let Some(mark) = complete_mark(&self.partial) {
            self.partial.clear();
            return Some(mark);
        }

        if is_prefix_of_pattern(&self.partial) {
            return None;
        }

        if b == ESC {
            self.partial.clear();
            self.partial.push(b);
        } else {
            self.partial.clear();
        }
        None
    }
}

fn complete_mark(bytes: &[u8]) -> Option<Mark> {
    if !bytes.starts_with(PREFIX) {
        return None;
    }
    let rest = &bytes[PREFIX.len()..];
    if rest == b"pre=" {
        Some(Mark::Pre)
    } else if rest == b"post=" {
        Some(Mark::Post)
    } else if rest == b"prompt=" {
        Some(Mark::Prompt)
    } else {
        None
    }
}

fn is_prefix_of_pattern(bytes: &[u8]) -> bool {
    if bytes.len() <= PREFIX.len() {
        return PREFIX.starts_with(bytes);
    }
    if !bytes.starts_with(PREFIX) {
        return false;
    }
    let rest = &bytes[PREFIX.len()..];
    for name in [b"pre".as_slice(), b"post".as_slice(), b"prompt".as_slice()] {
        if rest.len() <= name.len() {
            if name.starts_with(rest) {
                return true;
            }
        } else if rest.len() == name.len() + 1 {
            if rest[..name.len()] == *name && rest[name.len()] == b'=' {
                return true;
            }
        }
    }
    false
}

pub struct RowGate {
    zone: Zone,
    number: u64,
    wait: Option<(u64, Instant)>,
    pass_newline: bool,
    lame: bool,
    matcher: Matcher,
}

impl Default for RowGate {
    fn default() -> Self {
        Self::new()
    }
}

impl RowGate {
    pub fn new() -> RowGate {
        RowGate {
            zone: Zone::Off,
            number: 0,
            wait: None,
            pass_newline: false,
            lame: false,
            matcher: Matcher::new(),
        }
    }

    /// Bytes for VTE. `feed` goes to VTE now. When `rest` is not empty, or
    /// `waiting()` is Some, the caller keeps `rest` and gives it again
    /// (followed by newer bytes) after `seen` or `late` said true.
    pub fn take(&mut self, data: Vec<u8>, now: Instant) -> Piece {
        if self.wait.is_some() {
            return Piece {
                feed: Vec::new(),
                rest: data,
            };
        }

        let mut data = data;
        let mut i = 0usize;

        while i < data.len() {
            if self.zone != Zone::Fresh && self.matcher.is_idle() {
                let Some(pos) = data[i..].iter().position(|&b| b == ESC) else {
                    break;
                };
                i += pos;

                if data[i..].starts_with(PREFIX) {
                    let after = i + PREFIX.len();
                    if let Some((mark, len)) = match_name(&data[after..]) {
                        self.apply_mark(mark);
                        i = after + len;
                        continue;
                    }
                    if data[after..].len() < 7 && is_prefix_of_pattern(&data[i..]) {
                        for &b in &data[i..] {
                            if let Some(mark) = self.matcher.feed(b) {
                                self.apply_mark(mark);
                            }
                        }
                        break;
                    }
                } else if PREFIX.starts_with(&data[i..]) {
                    for &b in &data[i..] {
                        if let Some(mark) = self.matcher.feed(b) {
                            self.apply_mark(mark);
                        }
                    }
                    break;
                }

                i += 1;
                continue;
            }

            let b = data[i];
            if b == b'\n' && self.zone == Zone::Fresh && !self.lame {
                if !self.matcher.is_idle() {
                    self.matcher.reset();
                } else if self.pass_newline {
                    self.pass_newline = false;
                } else {
                    let rest = data.split_off(i);
                    self.number = self.number.wrapping_add(1);
                    data.extend_from_slice(&marker(self.number));
                    self.wait = Some((self.number, now + ROW_LIMIT));
                    self.pass_newline = true;
                    return Piece { feed: data, rest };
                }
            } else if let Some(mark) = self.matcher.feed(b) {
                self.apply_mark(mark);
            }
            i += 1;
        }

        if self.zone == Zone::Fresh
            && !data.is_empty()
            && self.matcher.is_idle()
            && seqcut_tail_clean(&data)
        {
            self.number = self.number.wrapping_add(1);
            data.extend_from_slice(&marker(self.number));
        }

        Piece {
            feed: data,
            rest: Vec::new(),
        }
    }

    /// VTE reported marker `n`. True = the gate waited for exactly this one:
    /// go on.
    pub fn seen(&mut self, n: u64) -> bool {
        self.lame = false;
        if let Some((waiting, _)) = self.wait {
            if waiting == n {
                self.wait = None;
                return true;
            }
        }
        if self.zone == Zone::Fresh && n == self.number {
            self.zone = Zone::Settled;
        }
        false
    }

    /// The time is over. True = the gate waited and gives up: go on.
    pub fn late(&mut self, now: Instant) -> bool {
        if let Some((_, deadline)) = self.wait {
            if now >= deadline {
                self.wait = None;
                self.lame = true;
                return true;
            }
        }
        false
    }

    /// The deadline while the gate waits.
    pub fn waiting(&self) -> Option<Instant> {
        self.wait.map(|(_, deadline)| deadline)
    }

    pub fn reset(&mut self) {
        self.zone = Zone::Off;
        self.wait = None;
        self.pass_newline = false;
        self.lame = false;
        self.matcher.reset();
    }

    fn apply_mark(&mut self, mark: Mark) {
        match mark {
            Mark::Prompt => {
                self.zone = Zone::Fresh;
                self.pass_newline = false;
            }
            Mark::Pre | Mark::Post => {
                self.zone = Zone::Off;
            }
        }
    }
}

fn match_name(bytes: &[u8]) -> Option<(Mark, usize)> {
    if bytes.starts_with(b"pre=") {
        Some((Mark::Pre, 4))
    } else if bytes.starts_with(b"post=") {
        Some((Mark::Post, 5))
    } else if bytes.starts_with(b"prompt=") {
        Some((Mark::Prompt, 7))
    } else {
        None
    }
}

fn seqcut_tail_clean(data: &[u8]) -> bool {
    let start = data.len().saturating_sub(65536);
    let tail = &data[start..];
    crate::seqcut::cut(tail) == tail.len()
}

pub fn marker(n: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(PREFIX.len() + 24);
    out.extend_from_slice(PREFIX);
    out.extend_from_slice(b"row=");
    out.extend_from_slice(n.to_string().as_bytes());
    out.extend_from_slice(b"\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(name: &str, value: &str) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(PREFIX);
        out.extend_from_slice(name.as_bytes());
        out.push(b'=');
        out.extend_from_slice(value.as_bytes());
        out.extend_from_slice(b"\x1b\\");
        out
    }

    fn strip(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i..].starts_with(PREFIX) {
                let rest = &bytes[i + PREFIX.len()..];
                if rest.starts_with(b"row=") {
                    let mut j = i + PREFIX.len() + 4;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    if bytes[j..].starts_with(b"\x1b\\") {
                        i = j + 2;
                        continue;
                    }
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        out
    }

    #[test]
    fn plain_output_passes_unchanged() {
        let mut gate = RowGate::new();
        let input = b"hello world\r\n".to_vec();
        let piece = gate.take(input.clone(), Instant::now());
        assert_eq!(piece.feed, input);
        assert!(piece.rest.is_empty());
        assert!(gate.waiting().is_none());
    }

    #[test]
    fn one_prompt_gets_free_marker() {
        let mut gate = RowGate::new();
        let mut input = mark("prompt", "x");
        input.extend_from_slice(b"$ ");
        let piece = gate.take(input.clone(), Instant::now());
        assert!(piece.rest.is_empty());
        assert!(gate.waiting().is_none());
        assert_eq!(strip(&piece.feed), input);
        assert!(piece.feed.ends_with(&marker(1)));
    }

    #[test]
    fn two_commands_typed_ahead() {
        let mut gate = RowGate::new();
        let mut input = Vec::new();
        input.extend_from_slice(&mark("post", "0"));
        input.extend_from_slice(&mark("prompt", "x"));
        input.extend_from_slice(b"$ ");
        input.extend_from_slice(b"false\r\n");
        input.extend_from_slice(&mark("pre", "1"));
        input.extend_from_slice(&mark("post", "1"));
        input.extend_from_slice(&mark("prompt", "x"));
        input.extend_from_slice(b"$ ");

        let mut pending = input.clone();
        let mut feeds: Vec<Vec<u8>> = Vec::new();
        let mut now = Instant::now();
        let mut guard = 0usize;
        while !pending.is_empty() {
            guard += 1;
            assert!(guard < 100);
            let piece = gate.take(pending, now);
            if !piece.feed.is_empty() {
                feeds.push(piece.feed);
            }
            if let Some(deadline) = gate.waiting() {
                now = deadline;
                let n = gate.number;
                assert!(gate.seen(n));
                pending = piece.rest;
            } else {
                pending = piece.rest;
            }
        }

        assert_eq!(feeds.len(), 2);
        assert!(strip(&feeds[0]).ends_with(b"false\r"));
        assert!(feeds[0].ends_with(&marker(1)));
        assert!(feeds[1].starts_with(b"\n"));
        assert!(strip(&feeds[1]).ends_with(b"$ "));
        assert!(feeds[1].ends_with(&marker(2)));

        let mut all = Vec::new();
        for f in &feeds {
            all.extend_from_slice(&strip(f));
        }
        assert_eq!(all, input);
    }

    #[test]
    fn newline_after_seen_makes_no_cut() {
        let mut gate = RowGate::new();
        let mut input = mark("prompt", "x");
        input.extend_from_slice(b"$ ");
        let piece = gate.take(input, Instant::now());
        assert!(gate.waiting().is_none());
        let n = gate.number;
        assert!(!gate.seen(n));
        let piece2 = gate.take(b"\nnext".to_vec(), Instant::now());
        assert!(piece2.rest.is_empty());
        assert!(gate.waiting().is_none());
        assert_eq!(strip(&piece2.feed), b"\nnext");
        assert!(piece.feed.ends_with(&marker(1)));
    }

    #[test]
    fn two_line_prompt_cuts_once() {
        let mut gate = RowGate::new();
        let mut input = mark("prompt", "x");
        input.extend_from_slice(b"line1\n$ ");
        let piece = gate.take(input.clone(), Instant::now());
        assert!(gate.waiting().is_some());
        assert!(piece.feed.ends_with(&marker(1)));
        assert!(piece.rest.starts_with(b"\n$ "));
        let n = gate.number;
        assert!(gate.seen(n));
        let piece2 = gate.take(piece.rest, Instant::now());
        assert!(piece2.rest.is_empty());
        assert!(gate.waiting().is_none());
        assert_eq!(strip(&piece2.feed), b"\n$ ");
    }

    #[test]
    fn mark_split_at_every_position() {
        let full = mark("prompt", "x");
        for split in 0..=full.len() {
            let mut gate = RowGate::new();
            let a = full[..split].to_vec();
            let b = full[split..].to_vec();
            let p1 = gate.take(a, Instant::now());
            let p2 = gate.take(b, Instant::now());
            let mut all = p1.feed;
            all.extend_from_slice(&p2.feed);
            assert_eq!(strip(&all), full);
            assert!(gate.waiting().is_none());
        }
    }

    #[test]
    fn late_gives_up_and_lame_blocks_cuts() {
        let mut gate = RowGate::new();
        let mut input = mark("prompt", "x");
        input.extend_from_slice(b"$ \n");
        let piece = gate.take(input, Instant::now());
        assert!(gate.waiting().is_some());
        let deadline = gate.waiting().unwrap();
        assert!(gate.late(deadline));
        assert!(gate.waiting().is_none());
        let piece2 = gate.take(piece.rest, Instant::now());
        assert!(piece2.rest.is_empty());
        assert_eq!(strip(&piece2.feed), b"\n");
        let piece3 = gate.take(b"more\n".to_vec(), Instant::now());
        assert!(piece3.rest.is_empty());
        assert_eq!(strip(&piece3.feed), b"more\n");
        let n = gate.number;
        assert!(!gate.seen(n));
        let piece4 = gate.take(b"again\n".to_vec(), Instant::now());
        assert!(piece4.rest.is_empty());
        assert_eq!(strip(&piece4.feed), b"again\n");
    }

    #[test]
    fn call_while_waiting_returns_rest() {
        let mut gate = RowGate::new();
        let mut input = mark("prompt", "x");
        input.extend_from_slice(b"$ \n");
        let _piece = gate.take(input, Instant::now());
        assert!(gate.waiting().is_some());
        let more = b"abc".to_vec();
        let piece2 = gate.take(more.clone(), Instant::now());
        assert!(piece2.feed.is_empty());
        assert_eq!(piece2.rest, more);
    }

    #[test]
    fn stream_of_many_commands_ends_and_loses_nothing() {
        let mut gate = RowGate::new();
        let mut input = Vec::new();
        for i in 0..200u64 {
            input.extend_from_slice(&mark("post", &i.to_string()));
            input.extend_from_slice(&mark("prompt", "x"));
            input.extend_from_slice(b"$ ");
            input.extend_from_slice(b"false\r\n");
            input.extend_from_slice(&mark("pre", &i.to_string()));
        }
        let mut pending = input.clone();
        let mut all = Vec::new();
        let mut now = Instant::now();
        let mut guard = 0usize;
        while !pending.is_empty() {
            guard += 1;
            assert!(guard < 10000);
            let piece = gate.take(pending, now);
            all.extend_from_slice(&strip(&piece.feed));
            if let Some(deadline) = gate.waiting() {
                now = deadline;
                let n = gate.number;
                assert!(gate.seen(n));
            }
            pending = piece.rest;
        }
        assert_eq!(all, input);
    }
}
