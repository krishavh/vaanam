//! Streaming scanner for program output on its way to VTE.
//! It passes bytes through unchanged, except for a few escape sequences that VTE
//! does not understand. Those are cut out and returned as events.
//! The input may be split at any byte boundary. The scanner never panics.
//! It uses `libc::memchr` for fast ESC searches in ground state and in collected
//! payloads. All other work is plain Rust.

pub const MAX_CLIPBOARD: usize = 1_400_000;
pub const MAX_NOTE: usize = 8192;
pub const MAX_PICTURE: usize = 24 * 1024 * 1024;

/// Which sequences the scanner takes. A sequence that is not taken passes through unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    pub clipboard: bool,
    pub notes: bool,
    pub keys: bool,
    pub pictures: bool,
    pub sync: bool,
}

impl Take {
    pub const NONE: Take = Take {
        clipboard: false,
        notes: false,
        keys: false,
        pictures: false,
        sync: false,
    };
    #[cfg(test)]
    pub const ALL: Take = Take {
        clipboard: true,
        notes: true,
        keys: true,
        pictures: true,
        sync: true,
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// OSC 52: the bytes after `52;` (selection, `;`, base64). Not decoded here.
    Clipboard(Vec<u8>),
    /// OSC 9, 777 or 99: the number, and the bytes after the first `;`.
    Note(u16, Vec<u8>),
    /// `CSI ? u`: the program asks for the keyboard flags.
    KeysAsk,
    /// `CSI > flags u`
    KeysPush(u32),
    /// `CSI < count u` (no number, or 0 = 1)
    KeysPop(u32),
    /// `CSI = flags ; mode u` (no mode, or 0 = 1)
    KeysSet(u32, u32),
    /// The program switched to the second screen (true) or back (false): `CSI ? 1049 h`/`l`, also 47 and 1047. NOT cut out: it passes through as well.
    Screen(bool),
    /// `ESC c`, full reset. NOT cut out: it passes through as well.
    Reset,
    /// `CSI n J` with n = 2 or 3. NOT cut out: it passes through as well.
    Erase(u32),
    /// Kitty graphics: the bytes between `ESC _ G` and the end.
    Kitty(Vec<u8>),
    /// Sixel: the whole text between `ESC P` and the end (parameters, `q`, data).
    Sixel(Vec<u8>),
    /// iTerm2: the bytes after `1337;` when they start with `File=`.
    File(Vec<u8>),
    /// A sequence of this kind was longer than its limit and was thrown away.
    TooLong(&'static str), // "clipboard", "note", "picture"
    /// `CSI ? 2026 h` / `CSI ? 2026 l`: synchronized output on or off.
    Sync(bool),
    /// `CSI ? 2026 $ p`: the program asks whether synchronized output is on.
    AskSync,
    /// `CSI 16 t`: the program asks for the size of a cell in pixels. Cut out.
    AskCell,
    /// `CSI ? 2048 h` / `l`: news of the window size on or off. Passes through.
    News(bool),
    /// `CSI ? 2048 $ p`: the program asks whether news of the window size is on. Cut out.
    AskNews,
    /// The window has a new size. The scanner never makes it; the relay does.
    Sized,
    /// The program cleared the screen from the upper left corner: `ESC [ H ESC [ J`, `ESC [ H ESC [ 0 J` or `ESC [ 1 ; 1 H ESC [ J`. NOT cut out: it passes through as well.
    EraseHome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Clipboard,
    Note(u16),
    Kitty,
    Sixel,
    File,
}

impl Kind {
    fn is_osc(self) -> bool {
        matches!(self, Kind::Clipboard | Kind::Note(_) | Kind::File)
    }
    fn limit(self) -> usize {
        match self {
            Kind::Clipboard => MAX_CLIPBOARD,
            Kind::Note(_) => MAX_NOTE,
            Kind::Kitty | Kind::Sixel | Kind::File => MAX_PICTURE,
        }
    }
    fn too_long_name(self) -> &'static str {
        match self {
            Kind::Clipboard => "clipboard",
            Kind::Note(_) => "note",
            Kind::Kitty | Kind::Sixel | Kind::File => "picture",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    OscNum,
    OscMaybeFile,
    CsiPrefix,
    CsiErase,
    CsiCell,
    CsiHome,
    CsiParams,
    StParams,
    KittyG,
    Collect,
    CollectEsc,
    Drop,
    DropEsc,
    Utf8,
}

pub struct Scanner {
    take: Take,
    state: State,
    held: Vec<u8>,
    collect: Vec<u8>,
    kind: Kind,
    limit: usize,
    osc_num: u32,
    osc_digits: u8,
    csi_prefix: u8,
    csi_params: Vec<u8>,
    csi_dollar: bool,
    file_matched: u8,
}

impl Scanner {
    pub fn new(take: Take) -> Scanner {
        let mut s = Scanner {
            take: Take::NONE,
            state: State::Ground,
            held: Vec::new(),
            collect: Vec::new(),
            kind: Kind::Clipboard,
            limit: 0,
            osc_num: 0,
            osc_digits: 0,
            csi_prefix: 0,
            csi_params: Vec::new(),
            csi_dollar: false,
            file_matched: 0,
        };
        s.set_take(take);
        s
    }

    /// Change the switches. Counts from the next sequence on.
    pub fn set_take(&mut self, take: Take) {
        self.take = take;
    }

    /// Append what VTE must see to `out`, and append the events with the length that `out` had when the event came.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>, events: &mut Vec<(usize, Event)>) {
        let mut i = 0usize;
        while i < input.len() {
            let b = input[i];
            match self.state {
                State::Ground => {
                    let start = i;
                    let mut pos = i;
                    loop {
                        let Some(rel) = find_esc(&input[pos..]) else {
                            let tail = utf8_tail(&input[start..]);
                            if tail > 0 {
                                let end = input.len() - tail;
                                if end > start {
                                    self.emit_ground(&input[start..end], out);
                                }
                                self.held.clear();
                                self.held.extend_from_slice(&input[end..]);
                                self.state = State::Utf8;
                            } else if input.len() > start {
                                self.emit_ground(&input[start..], out);
                            }
                            i = input.len();
                            break;
                        };
                        let esc = pos + rel;
                        let n = self.boring(&input[esc..]);
                        if n > 0 {
                            pos = esc + n;
                            continue;
                        }
                        if esc > start {
                            self.emit_ground(&input[start..esc], out);
                        }
                        self.held.clear();
                        self.held.push(0x1b);
                        self.state = State::Esc;
                        i = esc + 1;
                        break;
                    }
                }
                State::Esc => {
                    match b {
                        b']' => {
                            self.held.push(b']');
                            self.state = State::OscNum;
                            self.osc_num = 0;
                            self.osc_digits = 0;
                            i += 1;
                        }
                        b'P' => {
                            if self.take.pictures {
                                self.held.push(b'P');
                                self.state = State::StParams;
                                i += 1;
                            } else {
                                self.release_held(out);
                                self.state = State::Ground;
                            }
                        }
                        b'_' => {
                            if self.take.pictures {
                                self.held.push(b'_');
                                self.state = State::KittyG;
                                i += 1;
                            } else {
                                self.release_held(out);
                                self.state = State::Ground;
                            }
                        }
                        b'[' => {
                            self.held.push(b'[');
                            self.state = State::CsiPrefix;
                            i += 1;
                        }
                        b'c' => {
                            self.held.push(b'c');
                            out.extend_from_slice(&self.held);
                            self.held.clear();
                            events.push((out.len(), Event::Reset));
                            self.state = State::Ground;
                            i += 1;
                        }
                        0x1b => {
                            // First ESC passes, second is held.
                            out.push(0x1b);
                            self.held.clear();
                            self.held.push(0x1b);
                            self.state = State::Esc;
                            i += 1;
                        }
                        _ => {
                            // ESC is not part of a sequence we know: pass ESC and reprocess this byte.
                            out.push(0x1b);
                            self.held.clear();
                            self.state = State::Ground;
                        }
                    }
                }
                State::OscNum => {
                    if b.is_ascii_digit() {
                        if self.osc_digits >= 4 {
                            self.release_held(out);
                            self.state = State::Ground;
                        } else {
                            self.held.push(b);
                            self.osc_num = self
                                .osc_num
                                .saturating_mul(10)
                                .saturating_add((b - b'0') as u32);
                            self.osc_digits += 1;
                            i += 1;
                        }
                    } else if b == b';' {
                        if self.osc_digits == 0 {
                            self.release_held(out);
                            self.state = State::Ground;
                        } else {
                            let n = self.osc_num;
                            let taken = match n {
                                52 => self.take.clipboard,
                                9 | 777 | 99 => self.take.notes,
                                1337 => self.take.pictures,
                                _ => false,
                            };
                            if !taken {
                                self.release_held(out);
                                self.state = State::Ground;
                            } else if n == 1337 {
                                self.held.push(b';');
                                self.state = State::OscMaybeFile;
                                self.file_matched = 0;
                                i += 1;
                            } else {
                                self.held.clear();
                                self.collect.clear();
                                self.kind = match n {
                                    52 => Kind::Clipboard,
                                    9 => Kind::Note(9),
                                    777 => Kind::Note(777),
                                    99 => Kind::Note(99),
                                    _ => Kind::Clipboard,
                                };
                                self.limit = self.kind.limit();
                                self.state = State::Collect;
                                i += 1;
                            }
                        }
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::OscMaybeFile => {
                    const NEEDLE: &[u8] = b"File=";
                    let idx = self.file_matched as usize;
                    if idx < NEEDLE.len() && b == NEEDLE[idx] {
                        self.held.push(b);
                        self.file_matched += 1;
                        if self.file_matched as usize == NEEDLE.len() {
                            // Payload starts after "1337;", so it is "File=" plus what follows.
                            self.collect.clear();
                            self.collect.extend_from_slice(&self.held[7..]);
                            self.held.clear();
                            self.kind = Kind::File;
                            self.limit = self.kind.limit();
                            self.state = State::Collect;
                        }
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::CsiPrefix => {
                    if matches!(b, b'?' | b'>' | b'<' | b'=') {
                        self.held.push(b);
                        self.csi_prefix = b;
                        self.csi_params.clear();
                        self.csi_dollar = false;
                        self.state = State::CsiParams;
                        i += 1;
                    } else if self.take.pictures && (b == b'2' || b == b'3') {
                        self.held.push(b);
                        self.csi_prefix = b;
                        self.state = State::CsiErase;
                        i += 1;
                    } else if self.take.sync && b == b'1' {
                        self.held.push(b);
                        self.state = State::CsiCell;
                        i += 1;
                    } else if self.take.pictures && b == b'J' {
                        self.held.push(b);
                        out.extend_from_slice(&self.held);
                        self.held.clear();
                        if out.ends_with(b"\x1b[H\x1b[J")
                            || out.ends_with(b"\x1b[1;1H\x1b[J")
                        {
                            events.push((out.len(), Event::EraseHome));
                        }
                        self.state = State::Ground;
                        i += 1;
                    } else if self.take.pictures && b == b'0' {
                        self.held.push(b);
                        self.state = State::CsiHome;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::CsiCell => {
                    if self.held.len() == 3 && b == b'6' {
                        self.held.push(b);
                        i += 1;
                    } else if self.held.len() == 4 && b == b't' {
                        self.held.clear();
                        events.push((out.len(), Event::AskCell));
                        self.state = State::Ground;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::CsiHome => {
                    if b == b'J' {
                        self.held.push(b);
                        out.extend_from_slice(&self.held);
                        self.held.clear();
                        if out.ends_with(b"\x1b[H\x1b[0J")
                            || out.ends_with(b"\x1b[1;1H\x1b[0J")
                        {
                            events.push((out.len(), Event::EraseHome));
                        }
                        self.state = State::Ground;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::CsiErase => {
                    if b == b'J' {
                        self.held.push(b);
                        out.extend_from_slice(&self.held);
                        self.held.clear();
                        let n = (self.csi_prefix - b'0') as u32;
                        events.push((out.len(), Event::Erase(n)));
                        self.state = State::Ground;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::CsiParams => {
                    if self.csi_dollar {
                        if b == b'p' {
                            let ask_news = self.csi_params == b"2048";
                            self.held.clear();
                            self.csi_params.clear();
                            self.csi_dollar = false;
                            let ev = if ask_news {
                                Event::AskNews
                            } else {
                                Event::AskSync
                            };
                            events.push((out.len(), ev));
                            self.state = State::Ground;
                            i += 1;
                        } else {
                            self.release_held(out);
                            self.csi_params.clear();
                            self.csi_dollar = false;
                            self.state = State::Ground;
                            if b == 0x1b {
                                self.held.clear();
                                self.held.push(0x1b);
                                self.state = State::Esc;
                            } else {
                                out.push(b);
                            }
                            i += 1;
                        }
                    } else if b == b'$'
                        && self.take.sync
                        && self.csi_prefix == b'?'
                        && (self.csi_params == b"2026" || self.csi_params == b"2048")
                    {
                        self.held.push(b);
                        self.csi_dollar = true;
                        i += 1;
                    } else if b.is_ascii_digit() || b == b';' || b == b':' {
                        if self.csi_params.len() >= 64 {
                            self.release_held(out);
                            self.state = State::Ground;
                        } else {
                            self.held.push(b);
                            self.csi_params.push(b);
                            i += 1;
                        }
                    } else {
                        self.handle_csi_final(b, out, events);
                        i += 1;
                    }
                }
                State::StParams => {
                    if b.is_ascii_digit() || b == b';' {
                        if self.held.len() - 2 >= 64 {
                            self.release_held(out);
                            self.state = State::Ground;
                        } else {
                            self.held.push(b);
                            i += 1;
                        }
                    } else if b == b'q' {
                        self.collect.clear();
                        self.collect.extend_from_slice(&self.held[2..]);
                        self.collect.push(b'q');
                        self.held.clear();
                        self.kind = Kind::Sixel;
                        self.limit = self.kind.limit();
                        self.state = State::Collect;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::KittyG => {
                    if b == b'G' {
                        self.held.clear();
                        self.collect.clear();
                        self.kind = Kind::Kitty;
                        self.limit = self.kind.limit();
                        self.state = State::Collect;
                        i += 1;
                    } else {
                        self.release_held(out);
                        self.state = State::Ground;
                    }
                }
                State::Collect => {
                    // Fast path: copy a run of plain bytes in one go.
                    let start = i;
                    let rest = &input[start..];
                    let mut end = rest.len();
                    for (off, &c) in rest.iter().enumerate() {
                        let special = c == 0x1b
                            || c == 0x18
                            || c == 0x1a
                            || (self.kind.is_osc() && (c == 0x07 || c == 0xc2));
                        if special {
                            end = off;
                            break;
                        }
                    }
                    if end > 0 {
                        let room = self.limit.saturating_sub(self.collect.len());
                        let take = end.min(room);
                        self.collect.extend_from_slice(&rest[..take]);
                        i += take;
                    }
                    if i >= input.len() {
                        break;
                    }
                    let b = input[i];
                    if b == 0x18 || b == 0x1a {
                        // CAN or SUB cancels the sequence; the byte passes through.
                        self.collect.clear();
                        self.held.clear();
                        self.state = State::Ground;
                        out.push(b);
                        i += 1;
                    } else if b == 0x07 && self.kind.is_osc() {
                        self.finish_collect(out, events);
                        i += 1;
                    } else if b == 0x1b {
                        self.state = State::CollectEsc;
                        i += 1;
                    } else if b == 0xc2 && self.kind.is_osc() {
                        // Could be the C1 ST (0xC2 0x9C). Hold it until the next byte.
                        self.held.clear();
                        self.held.push(0xc2);
                        self.state = State::CollectEsc;
                        i += 1;
                    } else {
                        if self.collect.len() < self.limit {
                            self.collect.push(b);
                            i += 1;
                        } else {
                            // One byte over the limit: switch to drop mode.
                            self.collect.clear();
                            self.collect.shrink_to_fit();
                            self.state = State::Drop;
                            i += 1;
                        }
                    }
                }
                State::CollectEsc => {
                    // If held starts with 0xc2, this is the C1 ST check.
                    if !self.held.is_empty() && self.held[0] == 0xc2 {
                        if b == 0x9c {
                            self.held.clear();
                            self.finish_collect(out, events);
                            i += 1;
                        } else {
                            // Not C1 ST: the 0xc2 is data; look at b again in Collect.
                            self.held.clear();
                            if self.collect.len() < self.limit {
                                self.collect.push(0xc2);
                                self.state = State::Collect;
                            } else {
                                self.collect.clear();
                                self.collect.shrink_to_fit();
                                self.state = State::Drop;
                            }
                        }
                    } else if b == b'\\' {
                        self.finish_collect(out, events);
                        i += 1;
                    } else {
                        // Broken sequence: discard, and the ESC starts a new sequence with this byte.
                        self.collect.clear();
                        self.collect.shrink_to_fit();
                        self.held.clear();
                        self.held.push(0x1b);
                        self.state = State::Esc;
                    }
                }
                State::Drop => {
                    if b == 0x18 || b == 0x1a {
                        self.collect.clear();
                        self.held.clear();
                        self.state = State::Ground;
                        out.push(b);
                        i += 1;
                    } else if b == 0x07 && self.kind.is_osc() {
                        self.emit_too_long(out, events);
                        self.state = State::Ground;
                        i += 1;
                    } else if b == 0x1b {
                        self.state = State::DropEsc;
                        i += 1;
                    } else if b == 0xc2 && self.kind.is_osc() {
                        self.held.clear();
                        self.held.push(0xc2);
                        self.state = State::DropEsc;
                        i += 1;
                    } else {
                        i += 1;
                    }
                }
                State::DropEsc => {
                    if !self.held.is_empty() && self.held[0] == 0xc2 {
                        if b == 0x9c {
                            self.held.clear();
                            self.emit_too_long(out, events);
                            self.state = State::Ground;
                            i += 1;
                        } else {
                            // Not C1 ST: the 0xc2 is data (dropped); look at b again in Drop.
                            self.held.clear();
                            self.state = State::Drop;
                        }
                    } else if b == b'\\' {
                        self.emit_too_long(out, events);
                        self.state = State::Ground;
                        i += 1;
                    } else {
                        // Broken sequence: discard, ESC starts a new sequence with this byte.
                        self.collect.clear();
                        self.collect.shrink_to_fit();
                        self.held.clear();
                        self.held.push(0x1b);
                        self.state = State::Esc;
                    }
                }
                State::Utf8 => {
                    if (0x80..=0xbf).contains(&b) {
                        self.held.push(b);
                        let need = utf8_need(self.held[0]);
                        if self.held.len() >= need {
                            self.emit_ground(&self.held, out);
                            self.held.clear();
                            self.state = State::Ground;
                        }
                        i += 1;
                    } else {
                        // Not a continuation byte: the held bytes are not a letter after all.
                        self.emit_ground(&self.held, out);
                        self.held.clear();
                        self.state = State::Ground;
                        // Do not consume b: look at it again in Ground.
                    }
                }
            }
        }
    }

    /// Bytes that wait for the rest of a sequence (for tests and for the end of the program).
    #[allow(dead_code)] // used by tests
    pub fn held(&self) -> usize {
        self.held.len() + self.collect.len()
    }

    /// The raw bytes of a sequence that began and is not complete.
    pub fn unfinished(&self) -> Vec<u8> {
        let mut v = Vec::new();
        match self.state {
            State::Ground => {}
            State::Esc | State::OscNum | State::OscMaybeFile | State::CsiPrefix
            | State::CsiErase | State::CsiCell | State::CsiHome | State::CsiParams | State::StParams
            | State::KittyG => {
                v.extend_from_slice(&self.held);
            }
            State::Collect => {
                self.push_opening(&mut v);
                v.extend_from_slice(&self.collect);
            }
            State::CollectEsc => {
                self.push_opening(&mut v);
                v.extend_from_slice(&self.collect);
                if !self.held.is_empty() && self.held[0] == 0xc2 {
                    v.extend_from_slice(&self.held);
                } else {
                    v.push(0x1b);
                }
            }
            State::Drop | State::DropEsc => {
                self.push_drop_start(&mut v);
                if self.state == State::DropEsc {
                    if !self.held.is_empty() && self.held[0] == 0xc2 {
                        v.extend_from_slice(&self.held);
                    } else {
                        v.push(0x1b);
                    }
                }
            }
            State::Utf8 => {
                v.extend_from_slice(&self.held);
            }
        }
        if v.len() > 1024 * 1024 {
            v.clear();
            self.push_drop_start(&mut v);
            if matches!(self.state, State::DropEsc | State::CollectEsc) {
                if !self.held.is_empty() && self.held[0] == 0xc2 {
                    v.extend_from_slice(&self.held);
                } else {
                    v.push(0x1b);
                }
            }
        }
        v
    }

    fn emit_ground(&self, bytes: &[u8], out: &mut Vec<u8>) {
        if self.take.pictures {
            crate::picmark::hide(bytes, out);
        } else {
            out.extend_from_slice(bytes);
        }
    }

    fn push_opening(&self, v: &mut Vec<u8>) {
        match self.kind {
            Kind::Clipboard => v.extend_from_slice(b"\x1b]52;"),
            Kind::Note(n) => {
                v.extend_from_slice(b"\x1b]");
                v.extend_from_slice(n.to_string().as_bytes());
                v.push(b';');
            }
            Kind::Kitty => v.extend_from_slice(b"\x1b_G"),
            Kind::Sixel => v.extend_from_slice(b"\x1bP"),
            Kind::File => v.extend_from_slice(b"\x1b]1337;"),
        }
    }

    fn push_drop_start(&self, v: &mut Vec<u8>) {
        match self.kind {
            Kind::Clipboard | Kind::Note(_) | Kind::File => {
                v.extend_from_slice(b"\x1b]7999;x");
            }
            Kind::Kitty | Kind::Sixel => {
                v.extend_from_slice(b"\x1b_x");
            }
        }
    }

    fn boring(&self, rest: &[u8]) -> usize {
        if rest.len() < 2 || rest[0] != 0x1b {
            return 0;
        }
        match rest[1] {
            b'[' => {
                if rest.len() < 3 {
                    return 0;
                }
                let c = rest[2];
                if c == b'?' || c == b'>' || c == b'<' || c == b'=' {
                    return 0;
                }
                if c == b'2' || c == b'3' {
                    if rest.len() < 4 {
                        return 0;
                    }
                    let d = rest[3];
                    if d == b'J' && self.take.pictures {
                        return 0;
                    }
                    return 3;
                }
                if c == b'1' && self.take.sync {
                    let tail = &rest[2..];
                    if rest.len() < 6 {
                        if b"16t".starts_with(tail) {
                            return 0;
                        }
                        return 2;
                    }
                    if tail.starts_with(b"16t") {
                        return 0;
                    }
                    return 2;
                }
                if self.take.pictures && (c == b'J' || c == b'0') {
                    if c == b'0' && rest.len() >= 4 && rest[3] != b'J' {
                        return 2;
                    }
                    return 0;
                }
                2
            }
            b'(' | b')' | b'7' | b'8' | b'M' | b'=' | b'>' => 2,
            _ => 0,
        }
    }

    /// The program ended: give the bytes that still wait to `out`, except the bytes of a sequence that is being taken; go back to the start state.
    pub fn finish(&mut self, out: &mut Vec<u8>) {
        match self.state {
            State::Ground => {}
            State::Esc => {
                out.extend_from_slice(&self.held);
            }
            State::OscNum | State::OscMaybeFile | State::CsiPrefix | State::CsiErase
            | State::CsiCell | State::CsiHome | State::CsiParams | State::StParams
            | State::KittyG => {
                out.extend_from_slice(&self.held);
            }
            State::Collect | State::CollectEsc | State::Drop | State::DropEsc => {
                // A sequence that is being taken is cut out; its bytes are not given to VTE.
                // If it was broken by ESC, the ESC is not part of the taken sequence.
                if matches!(self.state, State::CollectEsc | State::DropEsc) {
                    if !self.held.is_empty() && self.held[0] == 0xc2 {
                        // C1 ST was pending: the 0xc2 is data of the sequence, cut out.
                    } else if self.state == State::CollectEsc {
                        // ESC was pending in a taken sequence: cut out.
                    }
                }
            }
            State::Utf8 => {
                out.extend_from_slice(&self.held);
            }
        }
        self.held.clear();
        self.collect.clear();
        self.collect.shrink_to_fit();
        self.state = State::Ground;
        self.osc_num = 0;
        self.osc_digits = 0;
        self.csi_prefix = 0;
        self.csi_params.clear();
        self.csi_dollar = false;
        self.file_matched = 0;
    }

    fn release_held(&mut self, out: &mut Vec<u8>) {
        if !self.held.is_empty() {
            out.extend_from_slice(&self.held);
            self.held.clear();
        }
        self.csi_dollar = false;
    }

    fn finish_collect(&mut self, out: &mut Vec<u8>, events: &mut Vec<(usize, Event)>) {
        let payload = std::mem::take(&mut self.collect);
        let ev = match self.kind {
            Kind::Clipboard => Event::Clipboard(payload),
            Kind::Note(n) => Event::Note(n, payload),
            Kind::Kitty => Event::Kitty(payload),
            Kind::Sixel => Event::Sixel(payload),
            Kind::File => Event::File(payload),
        };
        events.push((out.len(), ev));
        self.held.clear();
        self.state = State::Ground;
    }

    fn emit_too_long(&mut self, out: &mut Vec<u8>, events: &mut Vec<(usize, Event)>) {
        let name = self.kind.too_long_name();
        events.push((out.len(), Event::TooLong(name)));
        self.collect.clear();
        self.collect.shrink_to_fit();
        self.held.clear();
        self.state = State::Ground;
    }

    fn handle_csi_final(&mut self, b: u8, out: &mut Vec<u8>, events: &mut Vec<(usize, Event)>) {
        let prefix = self.csi_prefix;
        let params = &self.csi_params;
        self.csi_dollar = false;
        if b == b'u' && self.take.keys {
            let nums = parse_numbers(params);
            match prefix {
                b'?' => {
                    if nums.is_empty() {
                        self.held.clear();
                        self.csi_params.clear();
                        events.push((out.len(), Event::KeysAsk));
                        self.state = State::Ground;
                        return;
                    }
                }
                b'>' => {
                    let flags = nums.first().copied().unwrap_or(0);
                    self.held.clear();
                    self.csi_params.clear();
                    events.push((out.len(), Event::KeysPush(flags)));
                    self.state = State::Ground;
                    return;
                }
                b'<' => {
                    let count = nums.first().copied().unwrap_or(0);
                    let count = if count == 0 { 1 } else { count };
                    self.held.clear();
                    self.csi_params.clear();
                    events.push((out.len(), Event::KeysPop(count)));
                    self.state = State::Ground;
                    return;
                }
                b'=' => {
                    let flags = nums.first().copied().unwrap_or(0);
                    let mode = nums.get(1).copied().unwrap_or(0);
                    let mode = if mode == 0 { 1 } else { mode };
                    self.held.clear();
                    self.csi_params.clear();
                    events.push((out.len(), Event::KeysSet(flags, mode)));
                    self.state = State::Ground;
                    return;
                }
                _ => {}
            }
        }
        if prefix == b'?' && (b == b'h' || b == b'l') {
            if self.take.sync && params == b"2026" {
                self.held.clear();
                self.csi_params.clear();
                self.csi_dollar = false;
                events.push((out.len(), Event::Sync(b == b'h')));
                self.state = State::Ground;
                return;
            }
            let nums = parse_numbers(params);
            let screen = nums.iter().any(|&n| n == 1049 || n == 1047 || n == 47);
            let news = self.take.sync && nums.iter().any(|&n| n == 2048);
            if screen || news {
                // Pass the whole sequence through, then emit the events after it.
                self.held.push(b);
                out.extend_from_slice(&self.held);
                self.held.clear();
                self.csi_params.clear();
                self.csi_dollar = false;
                if screen {
                    events.push((out.len(), Event::Screen(b == b'h')));
                }
                if news {
                    events.push((out.len(), Event::News(b == b'h')));
                }
                self.state = State::Ground;
                return;
            }
        }
        // Not ours: release held bytes and reprocess the final byte as ground.
        self.release_held(out);
        self.csi_params.clear();
        self.state = State::Ground;
        // The final byte is not in held; feed it as ground by pushing it directly.
        // It cannot be ESC here because ESC is handled as a deciding byte and would
        // have been reprocessed; but if it is ESC, ground must see it as ESC.
        if b == 0x1b {
            self.held.clear();
            self.held.push(0x1b);
            self.state = State::Esc;
        } else {
            out.push(b);
        }
    }
}

/// How many bytes a UTF-8 letter that starts with `lead` needs.
fn utf8_need(lead: u8) -> usize {
    match lead {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    }
}

/// If the end of `data` is the beginning of a UTF-8 letter that needs more bytes,
/// return how many bytes to hold back. Only the last 3 bytes are looked at.
fn utf8_tail(data: &[u8]) -> usize {
    let n = data.len();
    if n == 0 {
        return 0;
    }
    let look = n.min(3);
    let tail = &data[n - look..];
    let mut i = tail.len();
    while i > 0 && (tail[i - 1] & 0xc0) == 0x80 {
        i -= 1;
    }
    if i == 0 {
        // All three are continuation bytes: the lead is further back and the letter is complete.
        return 0;
    }
    let lead = tail[i - 1];
    let need = match lead {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return 0,
    };
    let have = tail.len() - (i - 1);
    if have < need {
        have
    } else {
        0
    }
}

fn find_esc(rest: &[u8]) -> Option<usize> {
    // SAFETY: `rest` is a valid slice; `memchr` reads at most `rest.len()` bytes.
    let pos = unsafe {
        libc::memchr(
            rest.as_ptr() as *const libc::c_void,
            0x1b,
            rest.len(),
        )
    };
    if pos.is_null() {
        None
    } else {
        Some(pos as usize - rest.as_ptr() as usize)
    }
}

fn parse_numbers(params: &[u8]) -> Vec<u32> {
    let mut nums = Vec::new();
    let mut cur: u32 = 0;
    let mut any = false;
    for &b in params {
        if b.is_ascii_digit() {
            cur = cur.saturating_mul(10).saturating_add((b - b'0') as u32);
            any = true;
        } else if b == b';' || b == b':' {
            if any {
                nums.push(cur);
            } else {
                nums.push(0);
            }
            cur = 0;
            any = false;
        }
    }
    if any {
        nums.push(cur);
    }
    nums
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(take: Take, input: &[u8], cuts: &[usize]) -> (Vec<u8>, Vec<(usize, Event)>) {
        let mut s = Scanner::new(take);
        let mut out = Vec::new();
        let mut events = Vec::new();
        let mut last = 0usize;
        for &c in cuts {
            if c > last && c <= input.len() {
                s.feed(&input[last..c], &mut out, &mut events);
                last = c;
            }
        }
        if last < input.len() {
            s.feed(&input[last..], &mut out, &mut events);
        }
        s.finish(&mut out);
        (out, events)
    }

    fn run_all_cuts(take: Take, input: &[u8]) -> (Vec<u8>, Vec<(usize, Event)>) {
        let base = run(take, input, &[]);
        for cut in 1..input.len() {
            let got = run(take, input, &[cut]);
            assert_eq!(got, base, "cut at {} differs for {:?}", cut, input);
        }
        // byte by byte
        let cuts: Vec<usize> = (1..input.len()).collect();
        let got = run(take, input, &cuts);
        assert_eq!(got, base, "byte-by-byte differs for {:?}", input);
        base
    }

    #[test]
    fn plain_text_and_known_sequences_pass() {
        let take = Take::ALL;
        let cases: &[&[u8]] = &[
            b"hello world",
            b"\x1b[31mred\x1b[0m",
            b"\x1b]0;title\x07",
            b"\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\",
            b"\x1b]7;file://host/tmp\x07",
            b"\x1b]133;A\x07",
            b"\x1b]666;foo\x07",
            b"\x1bP$qm\x1b\\",
            b"\x1bPtmux;\x1b\\",
        ];
        for c in cases {
            let (out, ev) = run_all_cuts(take, c);
            assert_eq!(out, *c, "output changed for {:?}", c);
            assert!(ev.is_empty(), "unexpected events for {:?}: {:?}", c, ev);
        }
    }

    #[test]
    fn clipboard_event_and_off() {
        let input = b"\x1b]52;c;SGVsbG8=\x07";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::Clipboard(b"c;SGVsbG8=".to_vec()))]);
        let (out, ev) = run_all_cuts(Take::NONE, input);
        assert_eq!(out, input);
        assert!(ev.is_empty());
    }

    #[test]
    fn note_events_and_off() {
        for n in [9u16, 777, 99] {
            let input = format!("\x1b]{};hello\x07", n).into_bytes();
            let (out, ev) = run_all_cuts(Take::ALL, &input);
            assert!(out.is_empty());
            assert_eq!(ev, vec![(0, Event::Note(n, b"hello".to_vec()))]);
            let (out, ev) = run_all_cuts(Take::NONE, &input);
            assert_eq!(out, input);
            assert!(ev.is_empty());
        }
        // OSC 9 progress is a normal note.
        let input = b"\x1b]9;4;1;50\x07";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::Note(9, b"4;1;50".to_vec()))]);
    }

    #[test]
    fn keys_events() {
        let cases: &[(&[u8], Event)] = &[
            (b"\x1b[>1u", Event::KeysPush(1)),
            (b"\x1b[<u", Event::KeysPop(1)),
            (b"\x1b[<3u", Event::KeysPop(3)),
            (b"\x1b[=5;2u", Event::KeysSet(5, 2)),
            (b"\x1b[?u", Event::KeysAsk),
        ];
        for (input, want) in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert!(out.is_empty(), "out not empty for {:?}", input);
            assert_eq!(ev, vec![(0, want.clone())]);
            let (out, ev) = run_all_cuts(Take::NONE, input);
            assert_eq!(out, *input);
            assert!(ev.is_empty());
        }
        for input in [b"\x1b[u".as_slice(), b"\x1b[5u".as_slice()] {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, input);
            assert!(ev.is_empty());
        }
        for input in [
            b"\x1b[>c".as_slice(),
            b"\x1b[>4;2m".as_slice(),
            b"\x1b[?25l".as_slice(),
        ] {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, input);
            assert!(ev.is_empty());
        }
    }

    #[test]
    fn screen_events_pass_through() {
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[?1049h");
        assert_eq!(out, b"\x1b[?1049h");
        assert_eq!(ev, vec![(out.len(), Event::Screen(true))]);
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[?1;47l");
        assert_eq!(out, b"\x1b[?1;47l");
        assert_eq!(ev, vec![(out.len(), Event::Screen(false))]);
    }

    #[test]
    fn reset_passes_and_events() {
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1bc");
        assert_eq!(out, b"\x1bc");
        assert_eq!(ev, vec![(out.len(), Event::Reset)]);
    }

    #[test]
    fn erase_passes_and_events() {
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[2J");
        assert_eq!(out, b"\x1b[2J");
        assert_eq!(ev, vec![(out.len(), Event::Erase(2))]);
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[3J");
        assert_eq!(out, b"\x1b[3J");
        assert_eq!(ev, vec![(out.len(), Event::Erase(3))]);
        for input in [
            b"\x1b[2K".as_slice(),
            b"\x1b[23J".as_slice(),
            b"\x1b[3;1J".as_slice(),
            b"\x1b[2".as_slice(),
        ] {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, input);
            assert!(ev.is_empty(), "unexpected events for {:?}: {:?}", input, ev);
        }
        let (out, ev) = run_all_cuts(Take::NONE, b"\x1b[2J");
        assert_eq!(out, b"\x1b[2J");
        assert!(ev.is_empty());
    }

    #[test]
    fn broken_sequence() {
        let input = b"\x1b]52;c;abc\x1b[31m";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert_eq!(out, b"\x1b[31m");
        assert!(ev.is_empty());
    }

    #[test]
    fn limits() {
        let mut input = Vec::new();
        input.extend_from_slice(b"\x1b]52;c;");
        input.extend(std::iter::repeat(b'a').take(MAX_CLIPBOARD + 1));
        input.extend_from_slice(b"\x07after");
        let len = input.len();
        let mut cuts = vec![1, 2, 7, 8, 64 * 1024, 4093];
        for k in 1..=3 {
            if len >= k {
                cuts.push(len - k);
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        let (out, ev) = run(Take::ALL, &input, &cuts);
        assert_eq!(out, b"after");
        assert_eq!(ev, vec![(0, Event::TooLong("clipboard"))]);
        let (out, ev) = run(Take::ALL, &input, &[]);
        assert_eq!(out, b"after");
        assert_eq!(ev, vec![(0, Event::TooLong("clipboard"))]);

        let mut input = Vec::new();
        input.extend_from_slice(b"\x1b]52;c;");
        input.extend(std::iter::repeat(b'a').take(MAX_CLIPBOARD - 2));
        input.extend_from_slice(b"\x07");
        let (out, ev) = run(Take::ALL, &input, &[]);
        assert!(out.is_empty());
        assert_eq!(ev.len(), 1);
        match &ev[0].1 {
            Event::Clipboard(v) => assert_eq!(v.len(), MAX_CLIPBOARD),
            other => panic!("unexpected {:?}", other),
        }
    }

    #[test]
    fn two_sequences_and_held() {
        let input = b"\x1b]52;c;YQ==\x07\x1b]9;hi\x07";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(out.is_empty());
        assert_eq!(
            ev,
            vec![
                (0, Event::Clipboard(b"c;YQ==".to_vec())),
                (0, Event::Note(9, b"hi".to_vec())),
            ]
        );
        let mut s = Scanner::new(Take::ALL);
        let mut out = Vec::new();
        let mut ev = Vec::new();
        s.feed(b"\x1b", &mut out, &mut ev);
        assert_eq!(s.held(), 1);
        s.finish(&mut out);
        assert_eq!(out, b"\x1b");
    }

    #[test]
    fn c1_st_after_data() {
        // A 0xC2 that is not followed by 0x9C is data; the next byte is looked at again.
        let cases: &[&[u8]] = &[
            b"\x1b]9;a\xc2\x07",
            b"\x1b]9;a\xc2\x1b\\",
            b"\x1b]9;a\xc2\xc2\x9c",
        ];
        for input in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert!(out.is_empty(), "out not empty for {:?}", input);
            assert_eq!(ev, vec![(0, Event::Note(9, b"a\xc2".to_vec()))], "for {:?}", input);
        }
        // The same three in a sequence that is over its limit.
        let mut base = Vec::new();
        base.extend_from_slice(b"\x1b]9;");
        base.extend(std::iter::repeat(b'a').take(MAX_NOTE));
        let tails: &[&[u8]] = &[b"\xc2\x07", b"\xc2\x1b\\", b"\xc2\xc2\x9c"];
        for tail in tails {
            let mut input = base.clone();
            input.extend_from_slice(tail);
            let len = input.len();
            let mut cuts = vec![1, 2, 7, 8, 64 * 1024, 4093];
            for k in 1..=6 {
                if len >= k {
                    cuts.push(len - k);
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            let (out, ev) = run(Take::ALL, &input, &cuts);
            assert!(out.is_empty(), "out not empty for tail {:?}", tail);
            assert_eq!(ev, vec![(0, Event::TooLong("note"))], "for tail {:?}", tail);
        }
    }

    #[test]
    fn tamil_and_emoji_cut() {
        let input = "\u{0b85}\u{0bae}\u{0bcd}\u{0bae}\u{0bc0} \u{1f600}".as_bytes();
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert_eq!(out, input);
        assert!(ev.is_empty());
    }

    #[test]
    fn pictures() {
        let kitty = b"\x1b_Ga=T,f=100;AAAA\x1b\\";
        let (out, ev) = run_all_cuts(Take::ALL, kitty);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::Kitty(b"a=T,f=100;AAAA".to_vec()))]);

        let sixel = b"\x1bP0;1qabc\x1b\\";
        let (out, ev) = run_all_cuts(Take::ALL, sixel);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::Sixel(b"0;1qabc".to_vec()))]);

        let file = b"\x1b]1337;File=inline=1:AAAA\x07";
        let (out, ev) = run_all_cuts(Take::ALL, file);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::File(b"File=inline=1:AAAA".to_vec()))]);

        let not_file = b"\x1b]1337;Other=1\x07";
        let (out, ev) = run_all_cuts(Take::ALL, not_file);
        assert_eq!(out, not_file);
        assert!(ev.is_empty());
    }

    #[test]
    fn fuzz_no_panic_and_cut_invariance() {
        fn xorshift(state: &mut u64) -> u64 {
            let mut x = *state;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *state = x;
            x
        }
        let pieces: &[&[u8]] = &[
            b"\x1b]52;c;YQ==\x07",
            b"\x1b]9;hi\x07",
            b"\x1b[>1u",
            b"\x1b[<3u",
            b"\x1b[=5;2u",
            b"\x1b[?u",
            b"\x1b[?1049h",
            b"\x1b[?1;47l",
            b"\x1bc",
            b"\x1b_Ga=T\x1b\\",
            b"\x1bP0;1qabc\x1b\\",
            b"\x1b]1337;File=abc\x07",
            b"\x1b]0;title\x07",
            b"\x1b[31m",
            b"\x18",
            b"\x1a",
            b"\x1b",
            b"abc",
            b"\x07",
            b"\x1b\\",
            b"\xc2\x9c",
            b"\xe0\xae\x85",
            b"\xf0\x9f\x98\x80",
        ];
        let mut seed = 0x1234_5678_9abc_def0u64;
        for _ in 0..3000 {
            let n = (xorshift(&mut seed) % 12) as usize;
            let mut input = Vec::new();
            for _ in 0..n {
                let idx = (xorshift(&mut seed) as usize) % pieces.len();
                input.extend_from_slice(pieces[idx]);
            }
            let whole = run(Take::ALL, &input, &[]);
            let mut cuts = Vec::new();
            let mut pos = 0usize;
            while pos < input.len() {
                let step = (xorshift(&mut seed) as usize % 5) + 1;
                pos = (pos + step).min(input.len());
                if pos < input.len() {
                    cuts.push(pos);
                }
            }
            let cut = run(Take::ALL, &input, &cuts);
            assert_eq!(whole, cut, "cut mismatch for {:?}", input);
            let (out_none, ev_none) = run(Take::NONE, &input, &[]);
            assert_eq!(out_none, input, "NONE output differs for {:?}", input);
            for (_, ev) in &ev_none {
                assert!(
                    matches!(ev, Event::Screen(_) | Event::Reset),
                    "NONE events for {:?}: {:?}",
                    input,
                    ev_none
                );
            }
        }
    }

    #[test]
    fn fast_ground_is_the_same() {
        let input = b"\x1b[31mred\x1b[0m \x1b[2J\x1b[3J\x1b[2K\x1b[38;5;200m\x1b(B\x1b7\x1b[?25h\x1b[>1u\x1b]52;c;aGk=\x07\x1b\x1b[1m\x1b[\x1b[1m";
        let base = run(Take::ALL, input, &[]);
        for step in [1usize, 2, 3, 7] {
            let mut cuts = Vec::new();
            let mut p = step;
            while p < input.len() {
                cuts.push(p);
                p += step;
            }
            let got = run(Take::ALL, input, &cuts);
            assert_eq!(got.0, base.0, "output differs for step {}", step);
            let ev_base: Vec<Event> = base.1.iter().map(|(_, e)| e.clone()).collect();
            let ev_got: Vec<Event> = got.1.iter().map(|(_, e)| e.clone()).collect();
            assert_eq!(ev_got, ev_base, "events differ for step {}", step);
        }
        let (out_none, _ev_none) = run(Take::NONE, input, &[]);
        assert_eq!(out_none, input);
    }

    #[test]
    fn utf8_is_held() {
        let euro = "\u{20ac}".as_bytes();
        let mut input = vec![b'a'];
        input.extend_from_slice(euro);
        for cut in 0..=input.len() {
            let mut s = Scanner::new(Take::ALL);
            let mut out = Vec::new();
            let mut ev = Vec::new();
            s.feed(&input[..cut], &mut out, &mut ev);
            // After the first part, out must hold only whole letters.
            assert!(
                std::str::from_utf8(&out).is_ok(),
                "out is not whole letters at cut {}: {:?}",
                cut,
                out
            );
            s.feed(&input[cut..], &mut out, &mut ev);
            s.finish(&mut out);
            assert_eq!(out, input, "output differs at cut {}", cut);
        }
    }

    #[test]
    fn bad_utf8_passes() {
        let cases: &[&[u8]] = &[
            b"\xc3\x41",
            b"\xe2\x82\x41",
            b"\xf0\x9f\x1b\x5b\x6d",
            b"\xff\xfe",
            b"\x80\x80",
        ];
        for input in cases {
            let mut s = Scanner::new(Take::ALL);
            let mut out = Vec::new();
            let mut ev = Vec::new();
            for &b in *input {
                s.feed(&[b], &mut out, &mut ev);
            }
            s.finish(&mut out);
            assert_eq!(out, *input, "output differs for {:?}", input);
        }
    }

    #[test]
    fn unfinished_goes_on() {
        let input = b"a\x1b]52;c;aGk=\x07b\x1b_Gf=24;AAAA\x1b\\c\x1bP1;2q#1~\x1b\\d\x1b[?1049he\x1b]1337;File=inline=1:QUJD\x07f\x1b]9;hi\x07g\xe0\xae\x85\xf0\x9f\x98\x80h";
        let whole = run(Take::ALL, input, &[]);
        for cut in 0..=input.len() {
            let mut a = Scanner::new(Take::ALL);
            let mut out_a = Vec::new();
            let mut ev_a = Vec::new();
            a.feed(&input[..cut], &mut out_a, &mut ev_a);
            let mut b = Scanner::new(Take::ALL);
            let mut out_b = Vec::new();
            let mut ev_b = Vec::new();
            let un = a.unfinished();
            b.feed(&un, &mut out_b, &mut ev_b);
            b.feed(&input[cut..], &mut out_b, &mut ev_b);
            b.finish(&mut out_b);
            let mut out = out_a;
            out.extend_from_slice(&out_b);
            let mut ev = ev_a;
            ev.extend(ev_b);
            assert_eq!(out, whole.0, "output differs at cut {}", cut);
            let ev_whole: Vec<Event> = whole.1.iter().map(|(_, e)| e.clone()).collect();
            let ev_got: Vec<Event> = ev.iter().map(|(_, e)| e.clone()).collect();
            assert_eq!(ev_got, ev_whole, "events differ at cut {}", cut);
        }
    }

    #[test]
    fn sync_events_and_off() {
        let cases: &[(&[u8], Event)] = &[
            (b"\x1b[?2026h", Event::Sync(true)),
            (b"\x1b[?2026l", Event::Sync(false)),
            (b"\x1b[?2026$p", Event::AskSync),
        ];
        for (input, want) in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert!(out.is_empty(), "out not empty for {:?}", input);
            assert_eq!(ev, vec![(0, want.clone())]);
            let (out, ev) = run_all_cuts(Take::NONE, input);
            assert_eq!(out, *input);
            assert!(ev.is_empty());
        }
    }

    #[test]
    fn sync_other_forms_pass() {
        let cases: &[&[u8]] = &[
            b"\x1b[?1049;2026h",
            b"\x1b[?25$p",
            b"\x1b[?2026;1h",
            b"\x1b[?2026$q",
            b"\x1b[?2026$$p",
            b"\x1b[2026h",
        ];
        for input in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, *input, "output changed for {:?}", input);
            if *input == b"\x1b[?1049;2026h".as_slice() {
                assert_eq!(ev, vec![(out.len(), Event::Screen(true))]);
            } else {
                assert!(ev.is_empty(), "unexpected events for {:?}: {:?}", input, ev);
            }
        }
    }

    #[test]
    fn sync_split_and_unfinished() {
        let mut s = Scanner::new(Take::ALL);
        let mut out = Vec::new();
        let mut ev = Vec::new();
        s.feed(b"\x1b[?2026$", &mut out, &mut ev);
        assert_eq!(s.unfinished(), b"\x1b[?2026$");
        s.feed(b"p", &mut out, &mut ev);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::AskSync)]);
    }

    #[test]
    fn cell_size_ask() {
        let input = b"\x1b[16t";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::AskCell)]);
        let (out, ev) = run_all_cuts(Take::NONE, input);
        assert_eq!(out, input);
        assert!(ev.is_empty());
    }

    #[test]
    fn cell_size_other_forms_pass() {
        let cases: &[&[u8]] = &[
            b"\x1b[1m",
            b"\x1b[1;31m",
            b"\x1b[16;2t",
            b"\x1b[161t",
            b"\x1b[14t",
            b"\x1b[18t",
        ];
        for input in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, *input, "output changed for {:?}", input);
            assert!(ev.is_empty(), "unexpected events for {:?}: {:?}", input, ev);
        }
    }

    #[test]
    fn news_events_and_off() {
        for (input, want) in [
            (b"\x1b[?2048h".as_slice(), Event::News(true)),
            (b"\x1b[?2048l".as_slice(), Event::News(false)),
        ] {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, input);
            assert_eq!(ev, vec![(out.len(), want)]);
            let (out, ev) = run_all_cuts(Take::NONE, input);
            assert_eq!(out, input);
            assert!(ev.is_empty());
        }
        let input = b"\x1b[?1049;2048h";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert_eq!(out, input);
        assert_eq!(
            ev,
            vec![(out.len(), Event::Screen(true)), (out.len(), Event::News(true))]
        );
        let (out, ev) = run_all_cuts(Take::NONE, input);
        assert_eq!(out, input);
        assert_eq!(ev, vec![(out.len(), Event::Screen(true))]);
    }

    #[test]
    fn ask_news_and_off() {
        let input = b"\x1b[?2048$p";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(out.is_empty());
        assert_eq!(ev, vec![(0, Event::AskNews)]);
        let (out, ev) = run_all_cuts(Take::NONE, input);
        assert_eq!(out, input);
        assert!(ev.is_empty());
    }

    #[test]
    fn erase_home_event() {
        let cases: &[&[u8]] = &[
            b"\x1b[H\x1b[J",
            b"\x1b[H\x1b[0J",
            b"\x1b[1;1H\x1b[J",
        ];
        for input in cases {
            let (out, ev) = run_all_cuts(Take::ALL, input);
            assert_eq!(out, *input, "output changed for {:?}", input);
            assert_eq!(ev, vec![(out.len(), Event::EraseHome)], "for {:?}", input);
            let (out, ev) = run_all_cuts(Take::NONE, input);
            assert_eq!(out, *input);
            assert!(ev.is_empty());
        }
        // A J without a home before gives no event.
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[J");
        assert_eq!(out, b"\x1b[J");
        assert!(ev.is_empty());
        let (out, ev) = run_all_cuts(Take::ALL, b"\x1b[0J");
        assert_eq!(out, b"\x1b[0J");
        assert!(ev.is_empty());
        // Two pieces at each cut.
        for input in cases {
            for cut in 1..input.len() {
                let (out, ev) = run(Take::ALL, input, &[cut]);
                assert_eq!(out, *input, "output changed at cut {} for {:?}", cut, input);
                assert_eq!(ev, vec![(out.len(), Event::EraseHome)], "at cut {} for {:?}", cut, input);
            }
        }
    }

    #[test]
    fn placeholder_hidden() {
        let input = b"a\xf4\x8e\xbb\xaeb";
        let (out, ev) = run_all_cuts(Take::ALL, input);
        assert!(ev.is_empty());
        assert_eq!(out, b"a\x1b[8m\xf4\x8e\xbb\xae\x1b[28mb");
        let (out, ev) = run_all_cuts(Take::NONE, input);
        assert_eq!(out, input);
        assert!(ev.is_empty());
        // Cut in the middle of the placeholder.
        let mut s = Scanner::new(Take::ALL);
        let mut out = Vec::new();
        let mut ev = Vec::new();
        s.feed(&input[..2], &mut out, &mut ev);
        s.feed(&input[2..], &mut out, &mut ev);
        s.finish(&mut out);
        assert_eq!(out, b"a\x1b[8m\xf4\x8e\xbb\xae\x1b[28mb");
        assert!(ev.is_empty());
        // A letter that is not the placeholder passes unchanged.
        let other = b"a\xf4\x80\x80\x80b";
        let (out, ev) = run_all_cuts(Take::ALL, other);
        assert_eq!(out, other);
        assert!(ev.is_empty());
    }

    #[test]
    fn speed_colored_text() {
        let mut input = Vec::with_capacity(64 * 1024 * 1024);
        let chunk = b"\x1b[31mhello world\x1b[0m ";
        while input.len() < 64 * 1024 * 1024 {
            input.extend_from_slice(chunk);
        }
        let mut s = Scanner::new(Take::ALL);
        let mut out = Vec::with_capacity(input.len());
        let mut ev = Vec::new();
        let start = std::time::Instant::now();
        for piece in input.chunks(64 * 1024) {
            s.feed(piece, &mut out, &mut ev);
        }
        s.finish(&mut out);
        let elapsed = start.elapsed();
        assert_eq!(out.len(), input.len());
        if !cfg!(debug_assertions) {
            assert!(elapsed.as_secs_f64() < 1.0, "too slow: {:?}", elapsed);
        }
    }
}
