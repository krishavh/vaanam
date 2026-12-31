//! Kitty keyboard protocol (levels 1, 2, 4, 8 and 16) for the Vaanam terminal.
//! Flag 1 disambiguates keys that used to share a byte (Ctrl+I vs Tab, Ctrl+M vs Enter).
//! Flag 4 reports the shifted key when it differs from the base key.
//! All five flags (1, 2, 4, 8, 16) are supported.
//! Pure logic, std only: no GTK, no VTE, no I/O. Never panics.
//! The terminal widget calls `keycodes::encode` for keys and `Modes` for the protocol stack.

pub const SUPPORTED: u32 = 31;

/// One entry of a stack: the flags and the process group that made them (0 = not known).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    flags: u32,
    owner: i32,
}

/// What the program switched on: one stack for the first screen, one for the second (full-screen programs).
#[derive(Clone, Debug)]
pub struct Modes {
    first: Vec<Entry>,
    second: Vec<Entry>,
    second_screen: bool,
    mask: u32,
    news: Option<i32>,
}

impl Default for Modes {
    fn default() -> Modes {
        Modes::new()
    }
}

impl Modes {
    pub fn new() -> Modes {
        Modes {
            first: Vec::new(),
            second: Vec::new(),
            second_screen: false,
            mask: SUPPORTED,
            news: None,
        }
    }

    fn stack(&self) -> &Vec<Entry> {
        if self.second_screen {
            &self.second
        } else {
            &self.first
        }
    }

    fn stack_mut(&mut self) -> &mut Vec<Entry> {
        if self.second_screen {
            &mut self.second
        } else {
            &mut self.first
        }
    }

    /// Flags of the screen that shows now; 0 = the old way.
    pub fn flags(&self) -> u32 {
        self.stack().last().map(|e| e.flags).unwrap_or(0)
    }

    /// Keep only these flags from now on; the other bits go from every entry.
    pub fn allow(&mut self, mask: u32) {
        self.mask = mask & SUPPORTED;
        let m = self.mask;
        for e in self.first.iter_mut().chain(self.second.iter_mut()) {
            e.flags &= m;
        }
    }

    /// News of the window size (mode 2048): on with an owner, or off.
    pub fn set_news(&mut self, on: bool, owner: i32) {
        self.news = if on { Some(owner) } else { None };
    }

    /// True while the program asked for news of the window size.
    pub fn news(&self) -> bool {
        self.news.is_some()
    }

    /// `ESC [ ? 2048 ; 1 $ y` when on, `ESC [ ? 2048 ; 2 $ y` when off.
    pub fn news_answer(&self) -> Vec<u8> {
        let n = if self.news.is_some() { 1 } else { 2 };
        format!("\x1b[?2048;{}$y", n).into_bytes()
    }

    /// True while the second screen (a full-screen program) shows.
    pub fn is_second(&self) -> bool {
        self.second_screen
    }

    /// Push `flags & mask` with its owner; at most 16 entries per screen: the oldest goes.
    pub fn push(&mut self, flags: u32, owner: i32) {
        let v = flags & self.mask;
        let stack = self.stack_mut();
        if stack.len() >= 16 {
            stack.remove(0);
        }
        stack.push(Entry { flags: v, owner });
    }

    /// Pop `count` entries; more than there are = empty = flags 0.
    pub fn pop(&mut self, count: u32) {
        let stack = self.stack_mut();
        let n = count as usize;
        if n >= stack.len() {
            stack.clear();
        } else {
            let new_len = stack.len() - n;
            stack.truncate(new_len);
        }
    }

    /// 1 = replace, 2 = add these bits, 3 = take these bits away; other modes: nothing.
    /// Changes the top entry (an empty stack gets one) and gives it the new owner.
    pub fn set(&mut self, flags: u32, mode: u32, owner: i32) {
        let f = flags & self.mask;
        let stack = self.stack_mut();
        let top = stack.last().map(|e| e.flags).unwrap_or(0);
        let new_top = match mode {
            1 => f,
            2 => top | f,
            3 => top & !f,
            _ => return,
        };
        if stack.is_empty() {
            stack.push(Entry { flags: new_top, owner });
        } else if let Some(last) = stack.last_mut() {
            last.flags = new_top;
            last.owner = owner;
        }
    }

    /// Switch the stack; going to the second screen from the first one starts with an empty second stack.
    pub fn screen(&mut self, second: bool) {
        if second && !self.second_screen {
            self.second.clear();
        }
        self.second_screen = second;
    }

    /// Both empty, first screen, news off. The mask stays.
    pub fn reset(&mut self) {
        self.first.clear();
        self.second.clear();
        self.second_screen = false;
        self.news = None;
    }

    /// `ESC [ ? FLAGS u` for the current screen.
    pub fn answer(&self) -> Vec<u8> {
        format!("\x1b[?{}u", self.flags()).into_bytes()
    }

    /// `"1,5@321|0|1"` = first stack, second stack, 1 when the second screen is on.
    /// An entry with owner 0 is just its flags; news adds a fourth part `n` + owner.
    /// All empty, first screen and no news = `""`.
    pub fn to_text(&self) -> String {
        if self.first.is_empty()
            && self.second.is_empty()
            && !self.second_screen
            && self.news.is_none()
        {
            return String::new();
        }
        let fmt_stack = |v: &Vec<Entry>| -> String {
            let items: Vec<String> = v
                .iter()
                .map(|e| {
                    if e.owner == 0 {
                        e.flags.to_string()
                    } else {
                        format!("{}@{}", e.flags, e.owner)
                    }
                })
                .collect();
            items.join(",")
        };
        let mut out = format!(
            "{}|{}|{}",
            fmt_stack(&self.first),
            fmt_stack(&self.second),
            if self.second_screen { 1 } else { 0 }
        );
        if let Some(o) = self.news {
            out.push_str(&format!("|n{}", o));
        }
        out
    }

    /// Read `to_text` back. Flags are masked with SUPPORTED, at most 16 entries
    /// for each stack; wrong text = `Modes::new()`. The old form without owners works too.
    pub fn from_text(text: &str) -> Modes {
        if text.is_empty() {
            return Modes::new();
        }
        let mut parts = text.split('|');
        let first_s = match parts.next() {
            Some(s) => s,
            None => return Modes::new(),
        };
        let second_s = match parts.next() {
            Some(s) => s,
            None => return Modes::new(),
        };
        let screen_s = match parts.next() {
            Some(s) => s,
            None => return Modes::new(),
        };
        let news_s = parts.next();
        if parts.next().is_some() {
            return Modes::new();
        }
        let parse_stack = |s: &str| -> Option<Vec<Entry>> {
            if s.is_empty() {
                return Some(Vec::new());
            }
            let mut v: Vec<Entry> = Vec::new();
            for item in s.split(',') {
                let (flags_s, owner_s) = match item.find('@') {
                    Some(at) => (&item[..at], &item[at + 1..]),
                    None => (item, "0"),
                };
                let flags: u32 = flags_s.parse().ok()?;
                let owner: i32 = owner_s.parse().ok()?;
                if owner < 0 {
                    return None;
                }
                v.push(Entry {
                    flags: flags & SUPPORTED,
                    owner,
                });
            }
            if v.len() > 16 {
                let start = v.len() - 16;
                v = v[start..].to_vec();
            }
            Some(v)
        };
        let first = match parse_stack(first_s) {
            Some(v) => v,
            None => return Modes::new(),
        };
        let second = match parse_stack(second_s) {
            Some(v) => v,
            None => return Modes::new(),
        };
        let second_screen = match screen_s {
            "0" => false,
            "1" => true,
            _ => return Modes::new(),
        };
        let news = match news_s {
            None => None,
            Some(s) => {
                let rest = match s.strip_prefix('n') {
                    Some(r) => r,
                    None => return Modes::new(),
                };
                let n: i32 = match rest.parse() {
                    Ok(n) => n,
                    Err(_) => return Modes::new(),
                };
                if n < 0 {
                    return Modes::new();
                }
                Some(n)
            }
        };
        Modes {
            first,
            second,
            second_screen,
            mask: SUPPORTED,
            news,
        }
    }

    /// Remove every entry of both stacks whose owner is gone, and switch news off
    /// when its owner is gone. True when something changed.
    pub fn sweep(&mut self, front: Front, alive: &dyn Fn(i32) -> bool) -> bool {
        let before = self.first.len() + self.second.len();
        self.first.retain(|e| !gone(e.owner, front, alive));
        self.second.retain(|e| !gone(e.owner, front, alive));
        let mut changed = self.first.len() + self.second.len() != before;
        if let Some(o) = self.news {
            if gone(o, front, alive) {
                self.news = None;
                changed = true;
            }
        }
        changed
    }
}

/// The process group that has the terminal now, and the group of the shell that was started in it. 0 = not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Front {
    pub group: i32,
    pub shell: i32,
}

/// True when the program that switched something on is not there any more: it ended, or the shell is in front again.
pub fn gone(owner: i32, front: Front, alive: &dyn Fn(i32) -> bool) -> bool {
    if owner <= 0 || owner == front.group || owner == front.shell {
        return false;
    }
    if front.group > 0 && front.group == front.shell {
        return true;
    }
    !alive(owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_push_pop() {
        let mut md = Modes::new();
        assert_eq!(md.flags(), 0);
        md.push(3, 0);
        assert_eq!(md.flags(), 3 & SUPPORTED);
        md.push(0xFFFF_FFFF, 0);
        assert_eq!(md.flags(), SUPPORTED);
        md.pop(1);
        assert_eq!(md.flags(), 3 & SUPPORTED);
        md.pop(99);
        assert_eq!(md.flags(), 0);
    }

    #[test]
    fn modes_set_modes() {
        let mut md = Modes::new();
        md.set(1, 1, 0);
        assert_eq!(md.flags(), 1);
        md.set(4, 2, 0);
        assert_eq!(md.flags(), 5);
        md.set(1, 3, 0);
        assert_eq!(md.flags(), 4);
        md.set(0, 99, 0);
        assert_eq!(md.flags(), 4);

        let mut md2 = Modes::new();
        md2.push(1, 0);
        md2.set(4, 2, 0);
        assert_eq!(md2.flags(), 5);
        md2.set(1, 3, 0);
        assert_eq!(md2.flags(), 4);
        md2.set(0, 1, 0);
        assert_eq!(md2.flags(), 0);
    }

    #[test]
    fn modes_17_pushes() {
        let mut md = Modes::new();
        for i in 0..17u32 {
            md.push(i & SUPPORTED, 0);
        }
        // 17 pushes, oldest removed, top is 16 & SUPPORTED
        assert_eq!(md.flags(), 16 & SUPPORTED);
        // 16 entries remain: pop 15 leaves the first of the remaining (1 & SUPPORTED)
        md.pop(15);
        assert_eq!(md.flags(), 1 & SUPPORTED);
    }

    #[test]
    fn modes_screens() {
        let mut md = Modes::new();
        md.push(1, 0);
        assert_eq!(md.flags(), 1);
        md.screen(true);
        assert_eq!(md.flags(), 0);
        md.push(4, 0);
        assert_eq!(md.flags(), 4);
        md.screen(true);
        assert_eq!(md.flags(), 4);
        md.screen(false);
        assert_eq!(md.flags(), 1);
        md.screen(true);
        assert_eq!(md.flags(), 0);
        md.push(5, 0);
        md.screen(false);
        assert_eq!(md.flags(), 1);
        md.reset();
        assert_eq!(md.flags(), 0);
        md.screen(true);
        assert_eq!(md.flags(), 0);
    }

    #[test]
    fn modes_is_second() {
        let mut md = Modes::new();
        assert!(!md.is_second());
        md.screen(true);
        assert!(md.is_second());
        md.screen(false);
        assert!(!md.is_second());
    }

    #[test]
    fn modes_answer() {
        let mut md = Modes::new();
        assert_eq!(md.answer(), b"\x1b[?0u");
        md.push(5, 0);
        assert_eq!(md.answer(), b"\x1b[?5u");
        md.screen(true);
        assert_eq!(md.answer(), b"\x1b[?0u");
        md.push(1, 0);
        assert_eq!(md.answer(), b"\x1b[?1u");
    }

    #[test]
    fn modes_text_roundtrip() {
        let mut md = Modes::new();
        assert_eq!(md.to_text(), "");
        assert_eq!(Modes::from_text("").to_text(), "");

        md.push(1, 0);
        md.push(5, 0);
        assert_eq!(md.to_text(), "1,5||0");
        let back = Modes::from_text("1,5||0");
        assert_eq!(back.flags(), 5);
        assert_eq!(back.to_text(), "1,5||0");

        md.screen(true);
        md.push(4, 0);
        assert_eq!(md.to_text(), "1,5|4|1");
        let back = Modes::from_text("1,5|4|1");
        assert_eq!(back.flags(), 4);
        assert_eq!(back.to_text(), "1,5|4|1");

        // masking with SUPPORTED
        let m = Modes::from_text("7|0|0");
        assert_eq!(m.flags(), 7 & SUPPORTED);

        // wrong texts give an empty Modes
        for bad in ["x", "1,2", "1|2|3|4", "1|2|9", "a|b|0", "1|2", "|"] {
            assert_eq!(Modes::from_text(bad).to_text(), "", "bad: {:?}", bad);
        }
    }

    #[test]
    fn modes_owners_and_news_text() {
        let mut md = Modes::new();
        md.push(1, 0);
        md.push(5, 321);
        md.screen(true);
        md.push(4, 0);
        md.set_news(true, 321);
        assert_eq!(md.to_text(), "1,5@321|4|1|n321");
        let back = Modes::from_text("1,5@321|4|1|n321");
        assert_eq!(back.to_text(), "1,5@321|4|1|n321");
        assert_eq!(back.flags(), 4);
        assert!(back.news());

        // old form without owners still works
        let old = Modes::from_text("1,5|4|1");
        assert_eq!(old.to_text(), "1,5|4|1");
        assert_eq!(old.flags(), 4);
        assert!(!old.news());
    }

    #[test]
    fn modes_news_answer() {
        let mut md = Modes::new();
        assert_eq!(md.news_answer(), b"\x1b[?2048;2$y");
        md.set_news(true, 0);
        assert!(md.news());
        assert_eq!(md.news_answer(), b"\x1b[?2048;1$y");
        md.reset();
        assert!(!md.news());
        assert_eq!(md.news_answer(), b"\x1b[?2048;2$y");
    }

    #[test]
    fn modes_allow() {
        let mut md = Modes::new();
        md.push(31, 0);
        md.allow(7);
        assert_eq!(md.flags(), 7);
        md.push(31, 0);
        assert_eq!(md.flags(), 7);
    }

    #[test]
    fn modes_set_owner() {
        let mut md = Modes::new();
        md.push(1, 100);
        md.set(4, 2, 200);
        assert_eq!(md.to_text(), "5@200||0");
    }

    #[test]
    fn sweep_dead_program_keeps_shell() {
        let mut md = Modes::new();
        md.push(5, 100);
        md.push(31, 200);
        let front = Front { group: 100, shell: 100 };
        assert!(md.sweep(front, &|_| true));
        assert_eq!(md.flags(), 5);
    }

    #[test]
    fn sweep_program_in_front_stays() {
        let mut md = Modes::new();
        md.push(31, 200);
        let front = Front { group: 200, shell: 100 };
        assert!(!md.sweep(front, &|_| false));
        assert_eq!(md.flags(), 31);
    }

    #[test]
    fn sweep_other_group_uses_alive() {
        let mut md = Modes::new();
        md.push(31, 200);
        let front = Front { group: 300, shell: 100 };
        assert!(!md.sweep(front, &|_| true));
        assert_eq!(md.flags(), 31);
        assert!(md.sweep(front, &|_| false));
        assert_eq!(md.flags(), 0);
    }

    #[test]
    fn sweep_owner_zero_never_goes() {
        let mut md = Modes::new();
        md.push(31, 0);
        let front = Front { group: 300, shell: 100 };
        assert!(!md.sweep(front, &|_| false));
        assert_eq!(md.flags(), 31);
    }

    #[test]
    fn sweep_ends_news() {
        let mut md = Modes::new();
        md.set_news(true, 200);
        let front = Front { group: 100, shell: 100 };
        assert!(md.sweep(front, &|_| true));
        assert!(!md.news());
    }
}
