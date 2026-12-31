//! What a program may tell the window: clipboard (OSC 52), notes and progress
//! (OSC 9, 777, 99), and a small rate limiter for spoken or shown messages.
//! Input comes from any program, local or remote, and is never trusted.
//! Pure Rust, std only, no GTK. Nothing here panics.

use crate::voiceplan::clean_line;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    Clipboard,
    Primary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clip {
    Write { board: Board, text: String },
    Read,
    Refused(&'static str),
}

pub const MAX_TEXT: usize = 1_000_000;

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Decode standard or URL-safe base64. Padding may be missing, ASCII white
/// space is skipped, and any other byte makes the result None.
pub fn base64(data: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut chars: usize = 0;
    let mut pad: usize = 0;
    let mut seen_pad = false;

    for &b in data {
        if is_ascii_ws(b) {
            continue;
        }
        if b == b'=' {
            seen_pad = true;
            pad += 1;
            if pad > 2 {
                return None;
            }
            continue;
        }
        if seen_pad {
            return None;
        }
        let v = b64_val(b)?;
        buf = (buf << 6) | (v as u32);
        bits += 6;
        chars += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            if bits == 0 {
                buf = 0;
            } else {
                buf &= (1u32 << bits) - 1;
            }
        }
    }

    if pad > 0 {
        if (chars + pad) % 4 != 0 {
            return None;
        }
        if pad == 1 && chars % 4 != 3 {
            return None;
        }
        if pad == 2 && chars % 4 != 2 {
            return None;
        }
    } else if chars % 4 == 1 {
        return None;
    }

    Some(out)
}

/// `payload` is the bytes after `52;`: `selection;base64`.
pub fn clip(payload: &[u8]) -> Clip {
    let semi = match payload.iter().position(|&b| b == b';') {
        Some(i) => i,
        None => return Clip::Refused("form"),
    };
    let selection = &payload[..semi];
    let data = &payload[semi + 1..];
    let board = if selection == b"p" {
        Board::Primary
    } else {
        Board::Clipboard
    };

    if data == b"?" {
        return Clip::Read;
    }
    if data.is_empty() {
        return Clip::Refused("empty");
    }

    // Early size guard: no valid encoding of <= MAX_TEXT bytes is longer.
    let mut non_ws = 0usize;
    for &b in data {
        if !is_ascii_ws(b) {
            non_ws += 1;
        }
    }
    if non_ws > 1_333_336 {
        return Clip::Refused("size");
    }

    let decoded = match base64(data) {
        Some(v) => v,
        None => return Clip::Refused("form"),
    };
    if decoded.len() > MAX_TEXT {
        return Clip::Refused("size");
    }
    if decoded.is_empty() {
        return Clip::Refused("empty");
    }
    if decoded.contains(&0) {
        return Clip::Refused("text");
    }
    let text = match String::from_utf8(decoded) {
        Ok(s) => s,
        Err(_) => return Clip::Refused("text"),
    };
    if text.is_empty() {
        return Clip::Refused("empty");
    }
    Clip::Write { board, text }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    Off,
    Value(f32),
    Error(f32),
    Busy,
    Paused(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Note(Note),
    Progress(Progress),
    Nothing,
}

fn cut_chars(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in s.chars() {
        if count == max {
            out.push('\u{2026}');
            return out;
        }
        out.push(ch);
        count += 1;
    }
    out
}

fn clean_note_text(raw: &str, max: usize) -> String {
    let cleaned = clean_line(raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    cut_chars(trimmed, max)
}

fn make_note(title_raw: &str, body_raw: &str) -> Said {
    let mut title = clean_note_text(title_raw, 80);
    let mut body = clean_note_text(body_raw, 240);
    if body.is_empty() {
        if title.is_empty() {
            return Said::Nothing;
        }
        body = title;
        title = String::new();
    }
    Said::Note(Note { title, body })
}

fn parse_percent(s: &str) -> f32 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    match t.parse::<i32>() {
        Ok(v) => {
            let c = v.clamp(0, 100) as f32;
            c / 100.0
        }
        Err(_) => 0.0,
    }
}

fn parse_osc9(payload: &[u8]) -> Said {
    let s = String::from_utf8_lossy(payload);
    if let Some(rest) = s.strip_prefix("4;") {
        let mut parts = rest.splitn(3, ';');
        let state_s = parts.next().unwrap_or("");
        let pct_s = parts.next().unwrap_or("");
        let state = match state_s.trim().parse::<i32>() {
            Ok(v) => v,
            Err(_) => return Said::Nothing,
        };
        let pct = parse_percent(pct_s);
        let prog = match state {
            0 => Progress::Off,
            1 => Progress::Value(pct),
            2 => Progress::Error(pct),
            3 => Progress::Busy,
            4 => Progress::Paused(pct),
            _ => return Said::Nothing,
        };
        return Said::Progress(prog);
    }

    // ConEmu other functions: one or two digits followed by ';' or alone.
    let bytes = s.as_bytes();
    if !bytes.is_empty() {
        let mut i = 0usize;
        while i < bytes.len() && bytes[i].is_ascii_digit() && i < 2 {
            i += 1;
        }
        if i > 0 {
            if i == bytes.len() {
                return Said::Nothing;
            }
            if bytes[i] == b';' {
                return Said::Nothing;
            }
        }
    }

    make_note("", &s)
}

fn parse_osc777(payload: &[u8]) -> Said {
    let s = String::from_utf8_lossy(payload);
    let mut parts = s.splitn(3, ';');
    let first = parts.next().unwrap_or("");
    if first != "notify" {
        return Said::Nothing;
    }
    let title = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("");
    make_note(title, body)
}

#[derive(Clone, Debug)]
struct PendingNote {
    id: String,
    title: String,
    body: String,
    bytes: usize,
    seq: u64,
}

pub struct Notes {
    pending: Vec<PendingNote>,
    seq: u64,
}

impl Notes {
    pub fn new() -> Notes {
        Notes {
            pending: Vec::new(),
            seq: 0,
        }
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut PendingNote> {
        self.pending.iter_mut().find(|p| p.id == id)
    }

    fn drop_oldest(&mut self) {
        if let Some(pos) = self
            .pending
            .iter()
            .enumerate()
            .min_by_key(|(_, p)| p.seq)
            .map(|(i, _)| i)
        {
            self.pending.remove(pos);
        }
    }

    fn append_part(&mut self, id: &str, kind: u8, text: &str) {
        if self.find_mut(id).is_none() {
            while self.pending.len() >= 4 {
                self.drop_oldest();
            }
            self.seq += 1;
            self.pending.push(PendingNote {
                id: id.to_string(),
                title: String::new(),
                body: String::new(),
                bytes: 0,
                seq: self.seq,
            });
        }
        if let Some(p) = self.find_mut(id) {
            let add = text.len();
            if p.bytes + add > 4096 {
                let room = 4096usize.saturating_sub(p.bytes);
                if room > 0 {
                    let mut cut = room;
                    while cut > 0 && !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    if cut > 0 {
                        if kind == 0 {
                            p.title.push_str(&text[..cut]);
                        } else {
                            p.body.push_str(&text[..cut]);
                        }
                        p.bytes += cut;
                    }
                }
            } else {
                if kind == 0 {
                    p.title.push_str(text);
                } else {
                    p.body.push_str(text);
                }
                p.bytes += add;
            }
        }
    }

    fn finish(&mut self, id: &str) -> Said {
        let pos = match self.pending.iter().position(|p| p.id == id) {
            Some(i) => i,
            None => return Said::Nothing,
        };
        let p = self.pending.remove(pos);
        make_note(&p.title, &p.body)
    }

    fn parse_osc99(&mut self, payload: &[u8]) -> Said {
        let s = String::from_utf8_lossy(payload);
        let mut parts = s.splitn(2, ';');
        let meta = parts.next().unwrap_or("");
        let data = parts.next().unwrap_or("");

        let mut id = String::from("0");
        let mut done = true;
        let mut kind = 0u8; // 0 title, 1 body
        let mut enc = false;

        for pair in meta.split(':') {
            if pair.is_empty() {
                continue;
            }
            let mut kv = pair.splitn(2, '=');
            let k = kv.next().unwrap_or("");
            let v = kv.next().unwrap_or("");
            match k {
                "i" => {
                    id = v.chars().take(64).collect();
                }
                "d" => {
                    done = v != "0";
                }
                "p" => match v {
                    "title" => kind = 0,
                    "body" => kind = 1,
                    _ => return Said::Nothing,
                },
                "e" => {
                    enc = v == "1";
                }
                _ => {}
            }
        }

        let text = if enc {
            match base64(data.as_bytes()) {
                Some(v) => String::from_utf8_lossy(&v).into_owned(),
                None => return Said::Nothing,
            }
        } else {
            data.to_string()
        };

        self.append_part(&id, kind, &text);
        if done {
            self.finish(&id)
        } else {
            Said::Nothing
        }
    }

    pub fn take(&mut self, number: u16, payload: &[u8]) -> Said {
        match number {
            9 => parse_osc9(payload),
            777 => parse_osc777(payload),
            99 => self.parse_osc99(payload),
            _ => Said::Nothing,
        }
    }
}

pub struct Rate {
    times: Vec<i64>,
    last_text: String,
    last_text_at: i64,
}

impl Rate {
    pub fn new() -> Rate {
        Rate {
            times: Vec::new(),
            last_text: String::new(),
            last_text_at: i64::MIN / 2,
        }
    }

    /// `now` in milliseconds. True = show it. At most one in 2 s and at most
    /// 8 in 60 s; the same text again within 10 s = false.
    pub fn allow(&mut self, now: i64, text: &str) -> bool {
        // Clock that goes back must not block for ever.
        if now < self.last_text_at {
            self.times.clear();
            self.last_text_at = i64::MIN / 2;
        }
        self.times.retain(|&t| now.saturating_sub(t) < 60_000);
        if let Some(&last) = self.times.last() {
            if now.saturating_sub(last) < 2_000 {
                return false;
            }
        }
        if self.times.len() >= 8 {
            return false;
        }
        if text == self.last_text && now.saturating_sub(self.last_text_at) < 10_000 {
            return false;
        }
        self.times.push(now);
        self.last_text = text.to_string();
        self.last_text_at = now;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(s: &str) -> Option<Vec<u8>> {
        base64(s.as_bytes())
    }

    #[test]
    fn test_base64_lengths() {
        let mut wrong = Vec::new();
        let cases: &[(&[u8], &str)] = &[
            (b"", ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
        ];
        for (raw, enc) in cases {
            let got = b64(enc);
            if got.as_deref() != Some(*raw) {
                wrong.push(format!("{:?} -> {:?}", enc, got));
            }
            let no_pad = enc.trim_end_matches('=');
            let got2 = b64(no_pad);
            if got2.as_deref() != Some(*raw) {
                wrong.push(format!("{:?} -> {:?}", no_pad, got2));
            }
        }
        assert!(wrong.is_empty(), "base64 wrong: {:?}", wrong);
    }

    #[test]
    fn test_base64_url_and_bad() {
        let mut wrong = Vec::new();
        if b64("-_8=").is_none() {
            wrong.push("url alphabet".to_string());
        }
        if b64("Zm9v\nYmFy").as_deref() != Some(b"foobar") {
            wrong.push("whitespace".to_string());
        }
        if b64("Zm9v!").is_some() {
            wrong.push("bad char".to_string());
        }
        if b64("Z").is_some() {
            wrong.push("one char".to_string());
        }
        if b64("Zg===").is_some() {
            wrong.push("three pads".to_string());
        }
        if b64("Z=g=").is_some() {
            wrong.push("pad in middle".to_string());
        }
        assert!(wrong.is_empty(), "base64 bad wrong: {:?}", wrong);
    }

    #[test]
    fn test_clip() {
        let mut wrong = Vec::new();
        let w = clip(b"c;bHM=");
        if w != (Clip::Write { board: Board::Clipboard, text: "ls".into() }) {
            wrong.push(format!("clipboard: {:?}", w));
        }
        let p = clip(b"p;aGk=");
        if p != (Clip::Write { board: Board::Primary, text: "hi".into() }) {
            wrong.push(format!("primary: {:?}", p));
        }
        if clip(b"c;?") != Clip::Read {
            wrong.push("read".to_string());
        }
        if clip(b"c;") != Clip::Refused("empty") {
            wrong.push("empty".to_string());
        }
        if clip(b"c") != Clip::Refused("form") {
            wrong.push("no semicolon".to_string());
        }
        if clip(b"c;!!!!") != Clip::Refused("form") {
            wrong.push("bad base64".to_string());
        }
        if clip(b"c;AA==") != Clip::Refused("text") {
            wrong.push("nul".to_string());
        }
        if clip(b"c;/w==") != Clip::Refused("text") {
            wrong.push("not utf8".to_string());
        }
        let big = vec![b'A'; 1_333_337];
        if clip(&big) != Clip::Refused("form") {
            // no semicolon in big
            wrong.push("big no semicolon".to_string());
        }
        let mut big2 = b"c;".to_vec();
        big2.extend_from_slice(&vec![b'A'; 1_333_337]);
        if clip(&big2) != Clip::Refused("size") {
            wrong.push("big size".to_string());
        }
        assert!(wrong.is_empty(), "clip wrong: {:?}", wrong);
    }

    #[test]
    fn test_notes_9() {
        let mut n = Notes::new();
        let mut wrong = Vec::new();
        if n.take(9, b"4;1;50") != Said::Progress(Progress::Value(0.5)) {
            wrong.push("value".to_string());
        }
        if n.take(9, b"4;0;0") != Said::Progress(Progress::Off) {
            wrong.push("off".to_string());
        }
        if n.take(9, b"4;2;150") != Said::Progress(Progress::Error(1.0)) {
            wrong.push("error clamp".to_string());
        }
        if n.take(9, b"4;3") != Said::Progress(Progress::Busy) {
            wrong.push("busy".to_string());
        }
        if n.take(9, b"4;4;25") != Said::Progress(Progress::Paused(0.25)) {
            wrong.push("paused".to_string());
        }
        if n.take(9, b"4;9;1") != Said::Nothing {
            wrong.push("bad state".to_string());
        }
        if n.take(9, b"12;3") != Said::Nothing {
            wrong.push("conemu other".to_string());
        }
        if n.take(9, b"hello") != Said::Note(Note { title: "".into(), body: "hello".into() }) {
            wrong.push("plain note".to_string());
        }
        assert!(wrong.is_empty(), "notes 9 wrong: {:?}", wrong);
    }

    #[test]
    fn test_notes_777() {
        let mut n = Notes::new();
        let mut wrong = Vec::new();
        if n.take(777, b"notify;T;B") != Said::Note(Note { title: "T".into(), body: "B".into() }) {
            wrong.push("title body".to_string());
        }
        if n.take(777, b"notify;T") != Said::Note(Note { title: "".into(), body: "T".into() }) {
            wrong.push("title only".to_string());
        }
        if n.take(777, b"other;T;B") != Said::Nothing {
            wrong.push("other".to_string());
        }
        assert!(wrong.is_empty(), "notes 777 wrong: {:?}", wrong);
    }

    #[test]
    fn test_notes_99() {
        let mut n = Notes::new();
        let mut wrong = Vec::new();
        if n.take(99, b"i=1:d=0:p=title;Hello") != Said::Nothing {
            wrong.push("part1".to_string());
        }
        if n.take(99, b"i=1:p=body:d=1;World") != Said::Note(Note { title: "Hello".into(), body: "World".into() }) {
            wrong.push("part2".to_string());
        }
        if n.take(99, b"i=2:p=title;Only") != Said::Note(Note { title: "".into(), body: "Only".into() }) {
            wrong.push("title only".to_string());
        }
        if n.take(99, b"i=3:p=close;x") != Said::Nothing {
            wrong.push("close".to_string());
        }
        if n.take(99, b"i=4:p=body:e=1;V29ybGQ=") != Said::Note(Note { title: "".into(), body: "World".into() }) {
            wrong.push("encoded".to_string());
        }
        assert!(wrong.is_empty(), "notes 99 wrong: {:?}", wrong);
    }

    #[test]
    fn test_notes_clean_and_cut() {
        let mut n = Notes::new();
        let mut wrong = Vec::new();
        let s = n.take(9, b"a\nb\x1b[31mc");
        if s != Said::Note(Note { title: "".into(), body: "a bc".into() }) {
            wrong.push(format!("clean: {:?}", s));
        }
        let long = "x".repeat(300);
        let s = n.take(9, long.as_bytes());
        if let Said::Note(note) = s {
            if note.body.chars().count() != 241 || !note.body.ends_with('\u{2026}') {
                wrong.push(format!("cut: {} {:?}", note.body.chars().count(), note.body.chars().last()));
            }
        } else {
            wrong.push("long not note".to_string());
        }
        let tamil = "\u{0b85}\u{0b95}\u{0bcd}\u{0b95}\u{0bae}\u{0bcd}";
        let s = n.take(9, tamil.as_bytes());
        if let Said::Note(note) = s {
            if note.body.chars().count() > 241 {
                wrong.push("tamil too long".to_string());
            }
        }
        assert!(wrong.is_empty(), "clean/cut wrong: {:?}", wrong);
    }

    #[test]
    fn test_rate() {
        let mut r = Rate::new();
        let mut wrong = Vec::new();
        if !r.allow(0, "a") {
            wrong.push("first".to_string());
        }
        if r.allow(1999, "b") {
            wrong.push("1999".to_string());
        }
        if !r.allow(2000, "b") {
            wrong.push("2000".to_string());
        }
        if r.allow(3000, "b") {
            wrong.push("same text within 10s".to_string());
        }
        if !r.allow(12000, "b") {
            wrong.push("same text after 10s".to_string());
        }
        let mut r2 = Rate::new();
        for i in 0..8 {
            if !r2.allow(i * 2000, &format!("x{}", i)) {
                wrong.push(format!("burst {}", i));
            }
        }
        if r2.allow(16000, "x8") {
            wrong.push("ninth in 60s".to_string());
        }
        if !r2.allow(60001, "x9") {
            wrong.push("after 60s".to_string());
        }
        let mut r3 = Rate::new();
        if !r3.allow(10000, "a") {
            wrong.push("clock start".to_string());
        }
        if !r3.allow(5000, "b") {
            wrong.push("clock back".to_string());
        }
        if !r3.allow(7000, "c") {
            wrong.push("after back".to_string());
        }
        assert!(wrong.is_empty(), "rate wrong: {:?}", wrong);
    }
}
