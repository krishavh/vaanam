//! `vaanam --omarchy on | off | status`: Vaanam as the terminal of Omarchy.
//!
//! `on` writes in three places, each one read by Omarchy for this purpose, and `off` takes exactly that back:
//!   ~/.config/xdg-terminals.list                          one line at the top: the terminal of Super+Return
//!   ~/.local/state/omarchy/toggles/hypr/vaanam.lua        one window rule: this window is a terminal
//!   ~/.config/omarchy/icons/papercraft/vaanam.svg.tpl     the icon in the colours of the theme
//! A file with one of these names that is not ours is left alone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::omarchy;

const DESKTOP_ID: &str = "net.hd.Vaanam.desktop";
const MARK: &str = "vaanam --omarchy";
const LIST_HEAD: &str = "# Terminals in the order of preference, for xdg-terminal-exec. Written by vaanam --omarchy on.\n";

const RULE_LUA: &str = r#"-- Written by `vaanam --omarchy on`; `vaanam --omarchy off` removes it.
-- Vaanam is a terminal, as foot and the others in default/hypr/apps/terminals.lua: Super + C and Super + V send
-- Ctrl+Shift+C and Ctrl+Shift+V to it, and it gets the window opacity of a terminal.
o.window("net\\.hd\\.Vaanam", { tag = "+terminal" })
o.transparent_window("net\\.hd\\.Vaanam")
"#;
// Omarchy 3: Hyprland config before Lua.
const RULE_CONF: &str = r"# Written by `vaanam --omarchy on`; `vaanam --omarchy off` removes it.
windowrule = tag +terminal, match:class net\.hd\.Vaanam
";
const ICON: &str = include_str!("../../../data/vaanam-omarchy.svg.tpl");
const PLAIN_ICON: &str = include_str!("../../../data/vaanam.svg");

/// For the first start on Omarchy, while another terminal has Super+Return.
pub fn hint() -> Option<String> {
    let other = omarchy::here() && !Setup::here().is_default();
    other.then(|| "FOR SUPER+RETURN TYPE:  vaanam --omarchy on".to_string())
}

struct Setup {
    home: PathBuf,
    /// Omarchy 4 and newer: Lua config, icon sets.
    lua: bool,
}

pub fn run(what: &str) -> i32 {
    if !omarchy::here() {
        eprintln!("vaanam: no Omarchy theme found in ~/.local/state/omarchy/current or ~/.config/omarchy/current");
        return 1;
    }
    let s = Setup::here();
    let done = match what {
        "on" => s.on(),
        "off" => s.off(),
        "" | "status" => Ok(()),
        other => {
            eprintln!("vaanam: --omarchy on, off or status, not {other:?}");
            return 2;
        }
    };
    if let Err(e) = done {
        eprintln!("vaanam: {e}");
        return 1;
    }
    if !matches!(what, "" | "status") {
        s.tell_omarchy();
    }
    print!("{}", s.status());
    0
}

impl Setup {
    fn here() -> Setup {
        let home = omarchy::home();
        Setup { lua: omarchy::current_dir(&home) == Some(omarchy::current_dirs(&home)[0].clone()), home }
    }

    /// xdg-terminal-exec reads the list of the desktop before the general one.
    fn list(&self) -> PathBuf {
        let config = self.home.join(".config");
        let own = config.join("hyprland-xdg-terminals.list");
        if own.is_file() { own } else { config.join("xdg-terminals.list") }
    }

    fn rule(&self) -> (PathBuf, &'static str) {
        let dir = self.home.join(".local/state/omarchy/toggles/hypr");
        if self.lua { (dir.join("vaanam.lua"), RULE_LUA) } else { (dir.join("vaanam.conf"), RULE_CONF) }
    }

    fn icon(&self) -> PathBuf {
        self.home.join(".config/omarchy/icons/papercraft/vaanam.svg.tpl")
    }

    /// The icon of an install in ~/.local. Omarchy keeps an icon that is there, so ours makes room for the themed one.
    fn plain_icon(&self) -> PathBuf {
        self.home.join(".local/share/icons/hicolor/scalable/apps/vaanam.svg")
    }

    fn on(&self) -> io::Result<()> {
        let list = self.list();
        let old = read(&list)?;
        write(&list, &list_with(&old))?;
        let (rule, text) = self.rule();
        write_ours(&rule, text)?;
        if self.lua {
            write_ours(&self.icon(), ICON)?;
            if fs::read_to_string(self.plain_icon()).is_ok_and(|t| t == PLAIN_ICON) && !self.plain_icon().is_symlink() {
                fs::remove_file(self.plain_icon())?;
            }
        }
        Ok(())
    }

    fn off(&self) -> io::Result<()> {
        for name in ["hyprland-xdg-terminals.list", "xdg-terminals.list"] {
            let list = self.home.join(".config").join(name);
            let old = read(&list)?;
            match list_without(&old) {
                Some(new) if new != old => write(&list, &new)?,
                None if !old.is_empty() => fs::remove_file(&list)?,
                _ => {}
            }
        }
        remove_ours(&self.rule().0)?;
        remove_ours(&self.icon())
    }

    /// Hyprland reads the rule and Omarchy draws the icon. Both are optional: without a session nothing happens.
    fn tell_omarchy(&self) {
        for (program, args) in [("hyprctl", &["reload"][..]), ("omarchy-theme-set-icons", &[])] {
            let _ = Command::new(program).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        // Installed in ~/.local, and the themed icon is gone: the plain one comes back.
        let plain = self.plain_icon();
        let local = self.home.join(".local/share/applications").join(DESKTOP_ID).is_file();
        if local && !self.icon().is_file() && !plain.exists() {
            let _ = fs::remove_file(&plain);
            let _ = write(&plain, PLAIN_ICON);
        }
    }

    fn is_default(&self) -> bool {
        first_id(&read(&self.list()).unwrap_or_default()) == Some(DESKTOP_ID)
    }

    fn status(&self) -> String {
        let yes = |b: bool| if b { "yes" } else { "no" };
        let name = omarchy::current_dir(&self.home)
            .and_then(|d| fs::read_to_string(d.join("theme.name")).ok())
            .map_or("unknown".to_string(), |n| n.trim().to_string());
        let rule = self.rule().0;
        format!(
            "Omarchy theme:                          {name}\n\
             Super+Return opens Vaanam:              {}\n\
             Super+C and Super+V copy and paste:     {}\n",
            yes(self.is_default()),
            yes(is_ours(&rule)),
        )
    }
}

/// The first terminal of a list, without comments.
fn first_id(list: &str) -> Option<&str> {
    list.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'))
}

/// `list` with Vaanam in front. The other lines stay, so the terminal from before is the next choice.
fn list_with(list: &str) -> String {
    if list.trim().is_empty() {
        return format!("{LIST_HEAD}{DESKTOP_ID}\n");
    }
    if first_id(list) == Some(DESKTOP_ID) {
        return list.to_string();
    }
    let rest = list_without(list).unwrap_or_default();
    let at = rest.find(first_id(&rest).unwrap_or("\0")).unwrap_or(rest.len());
    let gap = if rest[..at].is_empty() || rest[..at].ends_with('\n') { "" } else { "\n" };
    format!("{}{gap}{DESKTOP_ID}\n{}", &rest[..at], &rest[at..])
}

/// `list` without Vaanam. None when nothing is left that somebody else wrote.
fn list_without(list: &str) -> Option<String> {
    let kept: String = list.split_inclusive('\n').filter(|l| l.trim() != DESKTOP_ID).collect();
    if kept.trim().is_empty() || kept == LIST_HEAD { None } else { Some(kept) }
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        r => r.map_err(|e| named(path, e)),
    }
}

fn named(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

/// Write through a link and keep the file: some people link their config files.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| named(dir, e))?;
    }
    fs::write(path, text).map_err(|e| named(path, e))
}

fn is_ours(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|t| t.contains(MARK))
}

fn write_ours(path: &Path, text: &str) -> io::Result<()> {
    if path.exists() && !is_ours(path) {
        eprintln!("vaanam: {} is not ours, left as it is", path.display());
        return Ok(());
    }
    write(path, text)
}

fn remove_ours(path: &Path) -> io::Result<()> {
    if is_ours(path) {
        fs::remove_file(path).map_err(|e| named(path, e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OMARCHY_LIST: &str = "# Terminal emulator preference order for xdg-terminal-exec\n\
                                # The first found and valid terminal will be used\nfoot.desktop\n";

    fn setup(tag: &str, lua: bool) -> Setup {
        let home = std::env::temp_dir().join(format!("vaanam-setup-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".config")).unwrap();
        Setup { home, lua }
    }

    /// All files below `dir` with their text.
    fn files(dir: &Path) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() { out.extend(files(&e.path())) } else { out.push((e.path(), fs::read_to_string(e.path()).unwrap())) }
        }
        out.sort();
        out
    }

    #[test]
    fn list_in_front_and_back_again() {
        for list in [OMARCHY_LIST, "foot.desktop", "kitty.desktop\nfoot.desktop\n", "# only a note\n", "\n-x.desktop\nfoot.desktop\n"] {
            let on = list_with(list);
            assert_eq!(first_id(&on), Some(DESKTOP_ID), "{list:?}");
            assert_eq!(list_with(&on), on, "twice is the same as once");
            assert_eq!(list_without(&on).as_deref(), Some(list), "{list:?}");
        }
        assert_eq!(list_with(OMARCHY_LIST), OMARCHY_LIST.replace("foot", "net.hd.Vaanam.desktop\nfoot"));
        assert_eq!(list_without(&list_with("")), None);
        assert_eq!(list_with("foot.desktop\nnet.hd.Vaanam.desktop\n"), "net.hd.Vaanam.desktop\nfoot.desktop\n");
    }

    #[test]
    fn on_and_off_leave_no_trace() {
        for lua in [true, false] {
            let s = setup(if lua { "lua" } else { "conf" }, lua);
            write(&s.home.join(".config/xdg-terminals.list"), OMARCHY_LIST).unwrap();
            let before = files(&s.home);
            s.on().unwrap();
            s.on().unwrap();
            assert_eq!(files(&s.home).len(), if lua { 3 } else { 2 });
            assert_eq!(s.status().matches("yes").count(), 2);
            s.off().unwrap();
            assert_eq!(files(&s.home), before);
            s.off().unwrap();
            assert_eq!(s.status().matches("no\n").count(), 2);
            let _ = fs::remove_dir_all(&s.home);
        }
    }

    #[test]
    fn a_file_of_the_user_stays() {
        let s = setup("foreign", true);
        write(&s.rule().0, "-- mine\n").unwrap();
        write(&s.plain_icon(), "<svg/>").unwrap();
        s.on().unwrap();
        assert_eq!(fs::read_to_string(s.rule().0).unwrap(), "-- mine\n");
        assert_eq!(fs::read_to_string(s.plain_icon()).unwrap(), "<svg/>");
        s.off().unwrap();
        assert_eq!(fs::read_to_string(s.rule().0).unwrap(), "-- mine\n");
        let _ = fs::remove_dir_all(&s.home);
    }

    #[test]
    fn the_list_of_the_desktop_comes_first() {
        let s = setup("own-list", true);
        write(&s.home.join(".config/hyprland-xdg-terminals.list"), "foot.desktop\n").unwrap();
        s.on().unwrap();
        assert!(!s.home.join(".config/xdg-terminals.list").exists());
        s.off().unwrap();
        assert_eq!(read(&s.home.join(".config/hyprland-xdg-terminals.list")).unwrap(), "foot.desktop\n");
        let _ = fs::remove_dir_all(&s.home);
    }
}
