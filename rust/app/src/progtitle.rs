//! The title that a program gives (OSC 0, OSC 2).

pub const MAX: usize = 80;

/// One clean line for the tab: control characters (also C1, DEL, tab and line breaks) become a space;
/// characters that cannot be seen are removed. U+200C and U+200D stay between two non-ASCII
/// characters, U+FE0F stays after a non-ASCII character. Runs of white space become one space, both
/// ends are trimmed. At most MAX characters: a longer one is cut to MAX - 1 characters + `…`.
pub fn clean(raw: &str) -> String {
    let mut buf: Vec<char> = Vec::new();
    let mut it = raw.chars().peekable();
    while let Some(c) = it.next() {
        if is_control(c) {
            buf.push(' ');
            continue;
        }
        if c == '\u{200C}' || c == '\u{200D}' {
            let prev_ok = buf.last().map_or(false, |p| !p.is_ascii());
            let next_ok = it.peek().map_or(false, |n| !n.is_ascii());
            if prev_ok && next_ok {
                buf.push(c);
            }
            continue;
        }
        if c == '\u{FE0F}' {
            if buf.last().map_or(false, |p| !p.is_ascii()) {
                buf.push(c);
            }
            continue;
        }
        if is_invisible(c) {
            continue;
        }
        buf.push(c);
    }

    // Collapse runs of white space and trim both ends.
    let mut out: Vec<char> = Vec::with_capacity(buf.len());
    let mut pending_space = false;
    for c in buf {
        if c.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        }
    }

    if out.len() > MAX {
        out.truncate(MAX - 1);
        while matches!(out.last().copied(), Some('\u{200D}') | Some('\u{FE0F}')) {
            out.pop();
        }
        out.push('\u{2026}');
    }
    out.into_iter().collect()
}

fn is_control(c: char) -> bool {
    let u = c as u32;
    u <= 0x1f || (0x7f..=0x9f).contains(&u)
}

fn is_invisible(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x3164 | 0xFEFF | 0xFFA0
    ) || (0x180B..=0x180F).contains(&u)
        || (0x200B..=0x200F).contains(&u)
        || (0x2028..=0x202E).contains(&u)
        || (0x2060..=0x206F).contains(&u)
        || (0xFE00..=0xFE0F).contains(&u)
        || (0xFFF0..=0xFFFB).contains(&u)
        || (0xE0000..=0xE0FFF).contains(&u)
}

/// Which title counts. `shell` is the title that the shell itself set (a prompt with a title in PS1):
/// that one is not shown for a program.
#[derive(Default, Debug)]
pub struct Titles {
    shell: String,
    now: String,
}

impl Titles {
    /// The terminal says that its title changed. `by_shell` = the shell itself stands in front,
    /// no program runs.
    pub fn changed(&mut self, raw: &str, by_shell: bool) {
        self.now = clean(raw);
        if by_shell {
            self.shell = self.now.clone();
        }
    }

    /// The title for the tab while a program runs: None when there is none, when it is empty after
    /// `clean`, or when it is still the one of the shell.
    pub fn shown(&self) -> Option<&str> {
        if self.now.is_empty() || self.now == self.shell {
            None
        } else {
            Some(self.now.as_str())
        }
    }

    /// A new prompt: the title of the last program does not count any more. What is there now
    /// belongs to the shell.
    pub fn prompt(&mut self) {
        self.shell = self.now.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_chars_become_one_space() {
        assert_eq!(clean("one\ntwo\tthree\x07").as_str(), "one two three");
        assert_eq!(clean("a\x1b[0mb").as_str(), "a [0mb");
    }

    #[test]
    fn invisible_marks_are_removed() {
        assert_eq!(clean("a\u{202E}b\u{200B}c").as_str(), "abc");
    }

    #[test]
    fn zwnj_between_tamil_letters_is_kept() {
        let s = "\u{0B95}\u{200C}\u{0B95}";
        assert_eq!(clean(s).as_str(), s);
    }

    #[test]
    fn zwj_in_family_emoji_is_kept() {
        let s = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(clean(s).as_str(), s);
    }

    #[test]
    fn long_title_is_cut_with_ellipsis() {
        let s = "a".repeat(200);
        let out = clean(&s);
        assert_eq!(out.chars().count(), MAX);
        assert_eq!(out, format!("{}\u{2026}", "a".repeat(MAX - 1)));
    }

    #[test]
    fn title_of_max_length_is_unchanged() {
        let s = "b".repeat(MAX);
        assert_eq!(clean(&s).as_str(), s.as_str());
    }

    #[test]
    fn white_space_only_is_empty() {
        assert_eq!(clean(" \t\n  ").as_str(), "");
    }

    #[test]
    fn titles_follow_shell_and_program() {
        let mut t = Titles::default();
        t.changed("me@nova1: ~", true);
        assert_eq!(t.shown(), None);
        t.changed("ONE", false);
        assert_eq!(t.shown(), Some("ONE"));
        t.changed("me@nova1: ~", false);
        assert_eq!(t.shown(), None);
        t.changed("TWO", false);
        t.prompt();
        assert_eq!(t.shown(), None);
    }
}
