//! The bytes of a key in the kitty keyboard protocol (all five flags).
//! Pure module: std only, no GTK, no I/O, no other module of the app.

pub const DISAMBIGUATE: u32 = 1;
pub const EVENTS: u32 = 2;
pub const ALTERNATES: u32 = 4;
pub const ALL_KEYS: u32 = 8;
pub const TEXT: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bit {
    Shift,
    Alt,
    Ctrl,
    Super,
    Hyper,
    Meta,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Esc,
    Enter,
    Tab,
    Backspace,
    /// A letter, digit or sign. base = the key without Shift, shifted = the key with Shift (only when Shift is held), us = the sign of the same key on a US keyboard.
    Char {
        base: char,
        shifted: Option<char>,
        us: Option<char>,
    },
    /// Number and last byte: Up = Legacy(1, b'A'), Insert = Legacy(2, b'~'), F5 = Legacy(15, b'~').
    Legacy(u32, u8),
    /// `CSI n u`: keypad, F13 and higher, media keys, Menu, Pause.
    Code(u32),
    /// Shift, Control and the like: number and its bit. AltGr has no bit.
    Modifier(u32, Option<Bit>),
    /// Caps Lock, Scroll Lock, Num Lock.
    Lock(u32),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    pub cmd: bool,
    pub caps: bool,
    pub num: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// The terminal widget sends the key in its own (old) way.
    Widget,
    /// Nothing is sent and the widget must not get the key.
    Nothing,
    Bytes(Vec<u8>),
}

pub fn encode(flags: u32, key: Key, mods: Mods, kind: Kind, text: Option<char>) -> Out {
    let release = kind == Kind::Release;
    let pass = if release {
        Out::Nothing
    } else {
        Out::Widget
    };
    let all = flags & ALL_KEYS != 0;
    let exact = flags & (DISAMBIGUATE | ALL_KEYS) != 0;
    let plain = !mods.ctrl && !mods.alt;

    if flags == 0 {
        return pass;
    }
    if release && flags & EVENTS == 0 {
        return Out::Nothing;
    }
    if mods.cmd && !matches!(key, Key::Modifier(..)) {
        return pass;
    }
    if matches!(key, Key::Other) {
        return pass;
    }
    if matches!(key, Key::Modifier(..) | Key::Lock(..)) && !all {
        return pass;
    }

    if !all {
        match key {
            Key::Enter | Key::Tab | Key::Backspace => {
                if release {
                    return Out::Nothing;
                }
                if !mods.shift && !mods.alt && !mods.ctrl {
                    return Out::Widget;
                }
                if flags & DISAMBIGUATE == 0 {
                    return Out::Widget;
                }
            }
            _ => {}
        }
    }

    if let Key::Char { base, .. } = key {
        if base.is_control() {
            return pass;
        }
    }

    let has_text = match key {
        Key::Char { .. } => true,
        Key::Code(_) => text.is_some(),
        _ => false,
    };
    if has_text && plain && !all {
        if release {
            return build_bytes(flags, key, mods, kind, text);
        }
        return Out::Widget;
    }

    if !exact && !release {
        if kind == Kind::Press || (kind == Kind::Repeat && flags & EVENTS == 0) {
            return Out::Widget;
        }
    }

    build_bytes(flags, key, mods, kind, text)
}

fn build_bytes(flags: u32, key: Key, mods: Mods, kind: Kind, text: Option<char>) -> Out {
    let all = flags & ALL_KEYS != 0;
    let release = kind == Kind::Release;

    let mut first = String::new();
    let mut legacy_last: Option<u8> = None;

    match key {
        Key::Esc => first.push_str("27"),
        Key::Enter => first.push_str("13"),
        Key::Tab => first.push_str("9"),
        Key::Backspace => first.push_str("127"),
        Key::Char { base, shifted, us } => {
            first.push_str(&(base as u32).to_string());
            if flags & ALTERNATES != 0 {
                let mut appended_shift = false;
                if mods.shift {
                    if let Some(sh) = shifted {
                        if sh != base {
                            first.push(':');
                            first.push_str(&(sh as u32).to_string());
                            appended_shift = true;
                        }
                    }
                }
                if let Some(u) = us {
                    if u != base {
                        if appended_shift {
                            first.push(':');
                        } else {
                            first.push_str("::");
                        }
                        first.push_str(&(u as u32).to_string());
                    }
                }
            }
        }
        Key::Legacy(n, last) => {
            first.push_str(&n.to_string());
            legacy_last = Some(last);
        }
        Key::Code(n) => first.push_str(&n.to_string()),
        Key::Modifier(n, _) => first.push_str(&n.to_string()),
        Key::Lock(n) => first.push_str(&n.to_string()),
        Key::Other => first.push_str("0"),
    }

    let mut m: u32 = 1;
    if mods.shift {
        m += 1;
    }
    if mods.alt {
        m += 2;
    }
    if mods.ctrl {
        m += 4;
    }
    if mods.cmd {
        m += 8;
    }
    if all {
        if mods.caps {
            m += 64;
        }
        if mods.num {
            m += 128;
        }
    }

    let event = if flags & EVENTS != 0 {
        match kind {
            Kind::Repeat => Some(2u32),
            Kind::Release => Some(3u32),
            Kind::Press => None,
        }
    } else {
        None
    };

    let second = if m == 1 && event.is_none() {
        String::new()
    } else if let Some(ev) = event {
        format!("{}:{}", m, ev)
    } else {
        m.to_string()
    };

    let plain = !mods.ctrl && !mods.alt;
    let third = if all && flags & TEXT != 0 && !release && plain {
        match text {
            Some(c) if !c.is_control() => Some((c as u32).to_string()),
            _ => None,
        }
    } else {
        None
    };

    let mut out = String::from("\x1b[");
    let omit_first = legacy_last.is_some() && first == "1" && second.is_empty() && third.is_none();
    if !omit_first {
        out.push_str(&first);
    }
    if !second.is_empty() {
        out.push(';');
        out.push_str(&second);
    }
    if let Some(t) = third {
        if second.is_empty() {
            out.push_str(";;");
        } else {
            out.push(';');
        }
        out.push_str(&t);
    }
    match legacy_last {
        Some(last) => out.push(last as char),
        None => out.push('u'),
    }

    Out::Bytes(out.into_bytes())
}

/// Text without a key (dead keys, input methods): flags with ALL_KEYS and TEXT: `ESC [ 0 ; ; c1 : c2 .. u` (decimal code points), else the UTF-8 bytes. Control characters are left out; nothing left = empty Vec.
pub fn text_only(flags: u32, text: &str) -> Vec<u8> {
    let mut filtered = String::new();
    for c in text.chars() {
        if !c.is_control() {
            filtered.push(c);
        }
    }
    if filtered.is_empty() {
        return Vec::new();
    }
    if flags & ALL_KEYS != 0 && flags & TEXT != 0 {
        let mut out = String::from("\x1b[0;;");
        let mut first = true;
        for c in filtered.chars() {
            if !first {
                out.push(':');
            }
            first = false;
            out.push_str(&(c as u32).to_string());
        }
        out.push('u');
        out.into_bytes()
    } else {
        filtered.into_bytes()
    }
}

/// Key from the name of a GDK keyval ("Up", "KP_5", "Shift_L"). None = not in the table (letters, digits, signs).
pub fn named(name: &str) -> Option<Key> {
    match name {
        "Escape" => Some(Key::Esc),
        "Return" | "ISO_Enter" => Some(Key::Enter),
        "Tab" | "ISO_Left_Tab" => Some(Key::Tab),
        "BackSpace" => Some(Key::Backspace),

        "Up" => Some(Key::Legacy(1, b'A')),
        "Down" => Some(Key::Legacy(1, b'B')),
        "Right" => Some(Key::Legacy(1, b'C')),
        "Left" => Some(Key::Legacy(1, b'D')),
        "End" => Some(Key::Legacy(1, b'F')),
        "Home" => Some(Key::Legacy(1, b'H')),
        "KP_Begin" => Some(Key::Legacy(1, b'E')),
        "Insert" => Some(Key::Legacy(2, b'~')),
        "Delete" => Some(Key::Legacy(3, b'~')),
        "Page_Up" => Some(Key::Legacy(5, b'~')),
        "Page_Down" => Some(Key::Legacy(6, b'~')),

        "F1" => Some(Key::Legacy(1, b'P')),
        "F2" => Some(Key::Legacy(1, b'Q')),
        "F3" => Some(Key::Legacy(13, b'~')),
        "F4" => Some(Key::Legacy(1, b'S')),
        "F5" => Some(Key::Legacy(15, b'~')),
        "F6" => Some(Key::Legacy(17, b'~')),
        "F7" => Some(Key::Legacy(18, b'~')),
        "F8" => Some(Key::Legacy(19, b'~')),
        "F9" => Some(Key::Legacy(20, b'~')),
        "F10" => Some(Key::Legacy(21, b'~')),
        "F11" => Some(Key::Legacy(23, b'~')),
        "F12" => Some(Key::Legacy(24, b'~')),

        "F13" => Some(Key::Code(57376)),
        "F14" => Some(Key::Code(57377)),
        "F15" => Some(Key::Code(57378)),
        "F16" => Some(Key::Code(57379)),
        "F17" => Some(Key::Code(57380)),
        "F18" => Some(Key::Code(57381)),
        "F19" => Some(Key::Code(57382)),
        "F20" => Some(Key::Code(57383)),
        "F21" => Some(Key::Code(57384)),
        "F22" => Some(Key::Code(57385)),
        "F23" => Some(Key::Code(57386)),
        "F24" => Some(Key::Code(57387)),
        "F25" => Some(Key::Code(57388)),
        "F26" => Some(Key::Code(57389)),
        "F27" => Some(Key::Code(57390)),
        "F28" => Some(Key::Code(57391)),
        "F29" => Some(Key::Code(57392)),
        "F30" => Some(Key::Code(57393)),
        "F31" => Some(Key::Code(57394)),
        "F32" => Some(Key::Code(57395)),
        "F33" => Some(Key::Code(57396)),
        "F34" => Some(Key::Code(57397)),
        "F35" => Some(Key::Code(57398)),

        "Caps_Lock" => Some(Key::Lock(57358)),
        "Scroll_Lock" => Some(Key::Lock(57359)),
        "Num_Lock" => Some(Key::Lock(57360)),

        "Print" => Some(Key::Code(57361)),
        "Pause" => Some(Key::Code(57362)),
        "Menu" => Some(Key::Code(57363)),

        "KP_0" => Some(Key::Code(57399)),
        "KP_1" => Some(Key::Code(57400)),
        "KP_2" => Some(Key::Code(57401)),
        "KP_3" => Some(Key::Code(57402)),
        "KP_4" => Some(Key::Code(57403)),
        "KP_5" => Some(Key::Code(57404)),
        "KP_6" => Some(Key::Code(57405)),
        "KP_7" => Some(Key::Code(57406)),
        "KP_8" => Some(Key::Code(57407)),
        "KP_9" => Some(Key::Code(57408)),
        "KP_Decimal" => Some(Key::Code(57409)),
        "KP_Divide" => Some(Key::Code(57410)),
        "KP_Multiply" => Some(Key::Code(57411)),
        "KP_Subtract" => Some(Key::Code(57412)),
        "KP_Add" => Some(Key::Code(57413)),
        "KP_Enter" => Some(Key::Code(57414)),
        "KP_Equal" => Some(Key::Code(57415)),
        "KP_Separator" => Some(Key::Code(57416)),
        "KP_Left" => Some(Key::Code(57417)),
        "KP_Right" => Some(Key::Code(57418)),
        "KP_Up" => Some(Key::Code(57419)),
        "KP_Down" => Some(Key::Code(57420)),
        "KP_Page_Up" => Some(Key::Code(57421)),
        "KP_Page_Down" => Some(Key::Code(57422)),
        "KP_Home" => Some(Key::Code(57423)),
        "KP_End" => Some(Key::Code(57424)),
        "KP_Insert" => Some(Key::Code(57425)),
        "KP_Delete" => Some(Key::Code(57426)),

        "AudioPlay" => Some(Key::Code(57428)),
        "AudioPause" => Some(Key::Code(57429)),
        "AudioStop" => Some(Key::Code(57432)),
        "AudioForward" => Some(Key::Code(57433)),
        "AudioRewind" => Some(Key::Code(57434)),
        "AudioNext" => Some(Key::Code(57435)),
        "AudioPrev" => Some(Key::Code(57436)),
        "AudioRecord" => Some(Key::Code(57437)),
        "AudioLowerVolume" => Some(Key::Code(57438)),
        "AudioRaiseVolume" => Some(Key::Code(57439)),
        "AudioMute" => Some(Key::Code(57440)),

        "Shift_L" => Some(Key::Modifier(57441, Some(Bit::Shift))),
        "Control_L" => Some(Key::Modifier(57442, Some(Bit::Ctrl))),
        "Alt_L" => Some(Key::Modifier(57443, Some(Bit::Alt))),
        "Super_L" => Some(Key::Modifier(57444, Some(Bit::Super))),
        "Hyper_L" => Some(Key::Modifier(57445, Some(Bit::Hyper))),
        "Meta_L" => Some(Key::Modifier(57446, Some(Bit::Meta))),
        "Shift_R" => Some(Key::Modifier(57447, Some(Bit::Shift))),
        "Control_R" => Some(Key::Modifier(57448, Some(Bit::Ctrl))),
        "Alt_R" => Some(Key::Modifier(57449, Some(Bit::Alt))),
        "Super_R" => Some(Key::Modifier(57450, Some(Bit::Super))),
        "Hyper_R" => Some(Key::Modifier(57451, Some(Bit::Hyper))),
        "Meta_R" => Some(Key::Modifier(57452, Some(Bit::Meta))),
        "ISO_Level3_Shift" => Some(Key::Modifier(57453, None)),
        "ISO_Level5_Shift" => Some(Key::Modifier(57454, None)),

        _ => None,
    }
}

fn in_range(keycode: u32, start: u32, s: &str) -> Option<char> {
    let idx = keycode.checked_sub(start)? as usize;
    s.as_bytes().get(idx).copied().map(|b| b as char)
}

/// The sign on a US keyboard of a Linux key code as GDK gives it (evdev code + 8). Lower case, without Shift.
pub fn us_char(keycode: u32) -> Option<char> {
    match keycode {
        10..=19 => in_range(keycode, 10, "1234567890"),
        20 => Some('-'),
        21 => Some('='),
        24..=33 => in_range(keycode, 24, "qwertyuiop"),
        34 => Some('['),
        35 => Some(']'),
        38..=46 => in_range(keycode, 38, "asdfghjkl"),
        47 => Some(';'),
        48 => Some('\''),
        49 => Some('`'),
        51 => Some('\\'),
        52..=58 => in_range(keycode, 52, "zxcvbnm"),
        59 => Some(','),
        60 => Some('.'),
        61 => Some('/'),
        65 => Some(' '),
        _ => None,
    }
}

/// The mods as they are AFTER the press or release of a modifier key: on Press and Repeat its bit is on, on Release its bit is `other_held`. For other keys: unchanged. Bits: Shift -> shift, Alt -> alt, Ctrl -> ctrl, Super and Meta -> cmd, Hyper -> nothing.
pub fn mods_after(key: Key, mut mods: Mods, kind: Kind, other_held: bool) -> Mods {
    if let Key::Modifier(_, Some(bit)) = key {
        let on = match kind {
            Kind::Press | Kind::Repeat => true,
            Kind::Release => other_held,
        };
        match bit {
            Bit::Shift => mods.shift = on,
            Bit::Alt => mods.alt = on,
            Bit::Ctrl => mods.ctrl = on,
            Bit::Super | Bit::Meta => mods.cmd = on,
            Bit::Hyper => {}
        }
    }
    mods
}

/// The keys that are down now and whose press the program could see. At most 32.
#[derive(Default)]
pub struct Down {
    entries: Vec<(u32, Key)>,
}

impl Down {
    pub fn new() -> Down {
        Down {
            entries: Vec::new(),
        }
    }

    /// Repeat when this key code is down already (and the stored key is replaced), else Press. More than 32 = not stored, but still Press.
    pub fn press(&mut self, keycode: u32, key: Key) -> Kind {
        if let Some(entry) = self.entries.iter_mut().find(|(code, _)| *code == keycode) {
            entry.1 = key;
            return Kind::Repeat;
        }
        if self.entries.len() < 32 {
            self.entries.push((keycode, key));
        }
        Kind::Press
    }

    /// The key that went down with this code, or None. Forgets it.
    pub fn release(&mut self, keycode: u32) -> Option<Key> {
        let pos = self.entries.iter().position(|(code, _)| *code == keycode)?;
        Some(self.entries.remove(pos).1)
    }

    /// True when another code than `keycode` holds a Modifier with the same Some(bit).
    pub fn other_held(&self, keycode: u32, key: Key) -> bool {
        let bit = match key {
            Key::Modifier(_, Some(b)) => b,
            _ => return false,
        };
        self.entries.iter().any(|(code, k)| {
            *code != keycode
                && matches!(k, Key::Modifier(_, Some(b)) if *b == bit)
        })
    }

    /// All keys that are down, in the order of their press. Empty afterwards.
    pub fn take_all(&mut self) -> Vec<Key> {
        self.entries.drain(..).map(|(_, k)| k).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a() -> Key {
        Key::Char {
            base: 'a',
            shifted: None,
            us: Some('a'),
        }
    }

    fn a_shift() -> Key {
        Key::Char {
            base: 'a',
            shifted: Some('A'),
            us: Some('a'),
        }
    }

    fn mods_shift() -> Mods {
        Mods {
            shift: true,
            ..Mods::default()
        }
    }

    fn mods_ctrl() -> Mods {
        Mods {
            ctrl: true,
            ..Mods::default()
        }
    }

    fn mods_alt() -> Mods {
        Mods {
            alt: true,
            ..Mods::default()
        }
    }

    fn mods_ctrl_shift() -> Mods {
        Mods {
            ctrl: true,
            shift: true,
            ..Mods::default()
        }
    }

    fn mods_alt_shift() -> Mods {
        Mods {
            alt: true,
            shift: true,
            ..Mods::default()
        }
    }

    fn mods_cmd() -> Mods {
        Mods {
            cmd: true,
            ..Mods::default()
        }
    }

    fn mods_caps() -> Mods {
        Mods {
            caps: true,
            ..Mods::default()
        }
    }

    fn mods_num() -> Mods {
        Mods {
            num: true,
            ..Mods::default()
        }
    }

    fn mods_ctrl_num() -> Mods {
        Mods {
            ctrl: true,
            num: true,
            ..Mods::default()
        }
    }

    fn bytes(s: &str) -> Out {
        Out::Bytes(s.as_bytes().to_vec())
    }

    #[test]
    fn encode_table() {
        let a = a();
        let a_shift = a_shift();
        let up = Key::Legacy(1, b'A');
        let insert = Key::Legacy(2, b'~');
        let f5 = Key::Legacy(15, b'~');
        let f3 = Key::Legacy(13, b'~');
        let esc = Key::Esc;
        let enter = Key::Enter;
        let tab = Key::Tab;
        let backspace = Key::Backspace;

        // flags 0
        assert_eq!(encode(0, a, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(0, a, Mods::default(), Kind::Release, None), Out::Nothing);

        // flags 1
        assert_eq!(encode(1, esc, Mods::default(), Kind::Press, None), bytes("\x1b[27u"));
        assert_eq!(encode(1, esc, mods_alt(), Kind::Press, None), bytes("\x1b[27;3u"));
        assert_eq!(encode(1, enter, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, enter, mods_shift(), Kind::Press, None), bytes("\x1b[13;2u"));
        assert_eq!(encode(1, tab, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, tab, mods_shift(), Kind::Press, None), bytes("\x1b[9;2u"));
        assert_eq!(encode(1, backspace, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, backspace, mods_ctrl(), Kind::Press, None), bytes("\x1b[127;5u"));
        assert_eq!(
            encode(
                1,
                Key::Char { base: 'i', shifted: None, us: Some('i') },
                mods_ctrl(),
                Kind::Press,
                None
            ),
            bytes("\x1b[105;5u")
        );
        assert_eq!(encode(1, a, mods_alt(), Kind::Press, None), bytes("\x1b[97;3u"));
        assert_eq!(encode(1, a, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, a_shift, mods_shift(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, up, Mods::default(), Kind::Press, None), bytes("\x1b[A"));
        assert_eq!(encode(1, up, mods_ctrl(), Kind::Press, None), bytes("\x1b[1;5A"));
        assert_eq!(encode(1, Key::Legacy(1, b'B'), Mods::default(), Kind::Press, None), bytes("\x1b[B"));
        assert_eq!(encode(1, Key::Legacy(1, b'H'), Mods::default(), Kind::Press, None), bytes("\x1b[H"));
        assert_eq!(encode(1, Key::Legacy(1, b'P'), Mods::default(), Kind::Press, None), bytes("\x1b[P"));
        assert_eq!(encode(1, Key::Legacy(1, b'E'), Mods::default(), Kind::Press, None), bytes("\x1b[E"));
        assert_eq!(encode(1, insert, Mods::default(), Kind::Press, None), bytes("\x1b[2~"));
        assert_eq!(encode(1, f5, Mods::default(), Kind::Press, None), bytes("\x1b[15~"));
        assert_eq!(encode(1, f5, mods_shift(), Kind::Press, None), bytes("\x1b[15;2~"));
        assert_eq!(encode(1, f3, Mods::default(), Kind::Press, None), bytes("\x1b[13~"));
        assert_eq!(encode(1, Key::Code(57414), Mods::default(), Kind::Press, None), bytes("\x1b[57414u"));
        assert_eq!(
            encode(1, Key::Code(57404), Mods::default(), Kind::Press, Some('5')),
            Out::Widget
        );
        assert_eq!(
            encode(1, Key::Modifier(57441, Some(Bit::Shift)), mods_shift(), Kind::Press, None),
            Out::Widget
        );
        assert_eq!(encode(1, up, mods_ctrl_num(), Kind::Press, None), bytes("\x1b[1;5A"));
        assert_eq!(encode(1, a, mods_cmd(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(1, a, mods_ctrl(), Kind::Repeat, None), bytes("\x1b[97;5u"));
        assert_eq!(encode(1, a, mods_ctrl(), Kind::Release, None), Out::Nothing);

        // flags 5
        assert_eq!(
            encode(5, a_shift, mods_ctrl_shift(), Kind::Press, None),
            bytes("\x1b[97:65;6u")
        );
        assert_eq!(
            encode(
                5,
                Key::Char { base: '2', shifted: Some('@'), us: Some('2') },
                mods_alt_shift(),
                Kind::Press,
                None
            ),
            bytes("\x1b[50:64;4u")
        );
        assert_eq!(
            encode(
                5,
                Key::Char { base: 'ф', shifted: None, us: Some('a') },
                mods_ctrl(),
                Kind::Press,
                None
            ),
            bytes("\x1b[1092::97;5u")
        );
        assert_eq!(
            encode(
                5,
                Key::Char { base: 'ф', shifted: Some('Ф'), us: Some('a') },
                mods_ctrl_shift(),
                Kind::Press,
                None
            ),
            bytes("\x1b[1092:1060:97;6u")
        );
        assert_eq!(
            encode(
                5,
                Key::Char { base: 'அ', shifted: None, us: Some('a') },
                mods_ctrl(),
                Kind::Press,
                None
            ),
            bytes("\x1b[2949::97;5u")
        );

        // flags 3
        assert_eq!(encode(3, a, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(3, a, Mods::default(), Kind::Repeat, None), Out::Widget);
        assert_eq!(encode(3, a, Mods::default(), Kind::Release, None), bytes("\x1b[97;1:3u"));
        assert_eq!(encode(3, up, Mods::default(), Kind::Repeat, None), bytes("\x1b[1;1:2A"));
        assert_eq!(encode(3, up, Mods::default(), Kind::Release, None), bytes("\x1b[1;1:3A"));
        assert_eq!(encode(3, a, mods_ctrl(), Kind::Repeat, None), bytes("\x1b[97;5:2u"));
        assert_eq!(encode(3, enter, Mods::default(), Kind::Release, None), Out::Nothing);
        assert_eq!(encode(3, enter, mods_shift(), Kind::Release, None), Out::Nothing);
        assert_eq!(encode(3, esc, Mods::default(), Kind::Release, None), bytes("\x1b[27;1:3u"));
        assert_eq!(
            encode(3, Key::Modifier(57441, Some(Bit::Shift)), Mods::default(), Kind::Release, None),
            Out::Nothing
        );

        // flags 2
        assert_eq!(encode(2, esc, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(2, esc, Mods::default(), Kind::Repeat, None), bytes("\x1b[27;1:2u"));
        assert_eq!(encode(2, up, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(2, up, Mods::default(), Kind::Release, None), bytes("\x1b[1;1:3A"));
        assert_eq!(
            encode(2, Key::Char { base: 'c', shifted: None, us: Some('c') }, mods_ctrl(), Kind::Press, None),
            Out::Widget
        );
        assert_eq!(
            encode(2, Key::Char { base: 'c', shifted: None, us: Some('c') }, mods_ctrl(), Kind::Release, None),
            bytes("\x1b[99;5:3u")
        );

        // flags 8
        assert_eq!(encode(8, a, Mods::default(), Kind::Press, None), bytes("\x1b[97u"));
        assert_eq!(encode(8, a_shift, mods_shift(), Kind::Press, None), bytes("\x1b[97;2u"));
        assert_eq!(encode(8, enter, Mods::default(), Kind::Press, None), bytes("\x1b[13u"));
        assert_eq!(encode(8, tab, Mods::default(), Kind::Press, None), bytes("\x1b[9u"));
        assert_eq!(encode(8, backspace, Mods::default(), Kind::Press, None), bytes("\x1b[127u"));
        assert_eq!(
            encode(8, Key::Modifier(57441, Some(Bit::Shift)), mods_shift(), Kind::Press, None),
            bytes("\x1b[57441;2u")
        );
        assert_eq!(encode(8, a, mods_caps(), Kind::Press, None), bytes("\x1b[97;65u"));
        assert_eq!(encode(8, a, mods_num(), Kind::Press, None), bytes("\x1b[97;129u"));
        assert_eq!(encode(8, up, mods_num(), Kind::Press, None), bytes("\x1b[1;129A"));
        assert_eq!(encode(8, a, Mods::default(), Kind::Release, None), Out::Nothing);

        // flags 10
        assert_eq!(encode(10, enter, Mods::default(), Kind::Release, None), bytes("\x1b[13;1:3u"));
        assert_eq!(encode(10, a, Mods::default(), Kind::Repeat, None), bytes("\x1b[97;1:2u"));
        assert_eq!(
            encode(10, Key::Modifier(57442, Some(Bit::Ctrl)), Mods::default(), Kind::Release, None),
            bytes("\x1b[57442;1:3u")
        );

        // flags 24
        assert_eq!(encode(24, a, Mods::default(), Kind::Press, Some('a')), bytes("\x1b[97;;97u"));
        assert_eq!(encode(24, a_shift, mods_shift(), Kind::Press, Some('A')), bytes("\x1b[97;2;65u"));
        assert_eq!(encode(24, a, mods_ctrl(), Kind::Press, None), bytes("\x1b[97;5u"));
        assert_eq!(encode(24, a, mods_alt(), Kind::Press, Some('a')), bytes("\x1b[97;3u"));
        assert_eq!(encode(24, enter, Mods::default(), Kind::Press, Some('\r')), bytes("\x1b[13u"));
        assert_eq!(
            encode(24, Key::Code(57404), Mods::default(), Kind::Press, Some('5')),
            bytes("\x1b[57404;;53u")
        );

        // flags 31
        assert_eq!(encode(31, a_shift, mods_shift(), Kind::Press, Some('A')), bytes("\x1b[97:65;2;65u"));
        assert_eq!(encode(31, a_shift, mods_shift(), Kind::Release, None), bytes("\x1b[97:65;2:3u"));
        assert_eq!(encode(31, a, Mods::default(), Kind::Repeat, Some('a')), bytes("\x1b[97;1:2;97u"));

        // flags 16 only
        assert_eq!(encode(16, a, Mods::default(), Kind::Press, None), Out::Widget);
        assert_eq!(encode(16, esc, Mods::default(), Kind::Press, None), Out::Widget);
    }

    #[test]
    fn text_only_table() {
        assert_eq!(text_only(24, "é"), b"\x1b[0;;233u".to_vec());
        assert_eq!(text_only(24, "கா"), b"\x1b[0;;2965:3006u".to_vec());
        assert_eq!(text_only(8, "é"), "é".as_bytes().to_vec());
        assert!(text_only(24, "\n").is_empty());
    }

    #[test]
    fn named_table() {
        assert_eq!(named("Up"), Some(Key::Legacy(1, b'A')));
        assert_eq!(named("F12"), Some(Key::Legacy(24, b'~')));
        assert_eq!(named("F13"), Some(Key::Code(57376)));
        assert_eq!(named("F35"), Some(Key::Code(57398)));
        assert_eq!(named("KP_9"), Some(Key::Code(57408)));
        assert_eq!(named("Shift_R"), Some(Key::Modifier(57447, Some(Bit::Shift))));
        assert_eq!(named("a"), None);
    }

    #[test]
    fn us_char_table() {
        assert_eq!(us_char(24), Some('q'));
        assert_eq!(us_char(58), Some('m'));
        assert_eq!(us_char(46), Some('l'));
        assert_eq!(us_char(9), None);
    }

    #[test]
    fn mods_after_table() {
        let shift_l = Key::Modifier(57441, Some(Bit::Shift));
        let base = Mods::default();
        let pressed = mods_after(shift_l, base, Kind::Press, false);
        assert!(pressed.shift);
        let released_other = mods_after(shift_l, pressed, Kind::Release, true);
        assert!(released_other.shift);
        let released_alone = mods_after(shift_l, pressed, Kind::Release, false);
        assert!(!released_alone.shift);
    }

    #[test]
    fn down_table() {
        let mut down = Down::new();
        let shift_l = Key::Modifier(57441, Some(Bit::Shift));
        let shift_r = Key::Modifier(57447, Some(Bit::Shift));
        let a = a();

        assert_eq!(down.press(10, a), Kind::Press);
        assert_eq!(down.press(10, a), Kind::Repeat);
        assert_eq!(down.release(10), Some(a));
        assert_eq!(down.release(10), None);

        assert_eq!(down.press(1, shift_l), Kind::Press);
        assert_eq!(down.press(2, shift_r), Kind::Press);
        assert!(down.other_held(1, shift_l));
        assert!(down.other_held(2, shift_r));
        assert!(down.other_held(3, shift_l));
        assert!(!down.other_held(3, a));

        let all = down.take_all();
        assert_eq!(all, vec![shift_l, shift_r]);
        assert!(down.take_all().is_empty());
    }
}
