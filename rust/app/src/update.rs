//! `vaanam --update`: the newest version, in the place of this one. The installer of the web page does the work, so
//! there is one way to install and not two. It asks GitHub, and only when the user starts it: no check in the background.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "krishavh/vaanam";
const HERE: &str = env!("CARGO_PKG_VERSION");

/// How this copy came to its place, so who can replace it.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Way {
    Installer,
    Source,
    Pacman,
    Deb,
    Unknown,
}

fn way(exe: &Path, home: &Path, mac: bool, tool: &dyn Fn(&str) -> bool) -> Way {
    if mac {
        let ours = exe.starts_with(home.join("Applications/Vaanam.app"));
        return if ours { Way::Installer } else { Way::Unknown };
    }
    if exe == home.join(".local/bin/vaanam") {
        Way::Installer
    } else if exe.starts_with(home.join(".local/share/vaanam/bin")) {
        Way::Source
    } else if exe == Path::new("/usr/bin/vaanam") {
        if tool("pacman") {
            Way::Pacman
        } else if tool("dpkg") {
            Way::Deb
        } else {
            Way::Unknown
        }
    } else {
        Way::Unknown
    }
}

/// "v0.9.1" or "0.9.1" as numbers. Only digits and dots: the text goes into addresses.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let v = version.trim();
    let mut parts = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut next = || parts.next().filter(|p| p.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
    let all = [next()?, next()?, next()?];
    parts.next().is_none().then_some(all)
}

fn tag(answer: &str) -> Option<String> {
    let json: serde_json::Value = serde_json::from_str(answer).ok()?;
    let [a, b, c] = numbers(json.get("tag_name")?.as_str()?)?;
    Some(format!("{a}.{b}.{c}"))
}

fn curl(url: &str) -> Result<String, String> {
    let out = Command::new("curl").args(["-fsSL", "--max-time", "30", url]).output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("no answer from GitHub. {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

fn by_hand(way: Way, new: &str) -> String {
    match way {
        Way::Source => "This copy was built from source. In its folder:\n  git pull && (cd rust/app && cargo build --release) && ./install.sh".into(),
        Way::Pacman => "This copy is an Arch package. In the folder of its PKGBUILD:\n  git pull && makepkg -si".into(),
        Way::Deb => format!(
            "This copy is a package of the system:\n  curl -fLO https://github.com/{REPO}/releases/download/v{new}/vaanam_{new}_amd64.deb\n  sudo apt install ./vaanam_{new}_amd64.deb"
        ),
        Way::Installer | Way::Unknown => format!(
            "The installer did not put this copy here, so it cannot replace it. A new copy:\n  curl -fsSL https://raw.githubusercontent.com/{REPO}/main/get.sh | bash"
        ),
    }
}

/// The version that the program in this place has now.
fn installed(exe: &Path) -> Option<[u64; 3]> {
    let out = Command::new(exe).arg("--version").output().ok()?;
    numbers(String::from_utf8_lossy(&out.stdout).split_whitespace().last()?)
}

fn update(check: bool) -> Result<(), String> {
    let new = tag(&curl(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?)
        .ok_or("the answer of GitHub has no version in it")?;
    if numbers(&new) <= numbers(HERE) {
        println!("Vaanam {HERE} is the newest version.");
        return Ok(());
    }
    println!("Vaanam {new} is there. You have {HERE}.");
    if check {
        println!("To install it: vaanam --update");
        return Ok(());
    }
    let mac = crate::os::is_mac();
    let exe = crate::os::exe().map_err(|e| e.to_string())?;
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
    let home = home.canonicalize().unwrap_or(home);
    let way = way(&exe, &home, mac, &|name| Path::new("/usr/bin").join(name).exists());
    let place = exe.to_string_lossy();
    // get.sh knows these words. It comes from the new release, so a later one can do it in another way.
    let into: &[&str] = match way {
        Way::Installer => &[],
        Way::Source => &["--into", "file", &place],
        Way::Pacman => &["--into", "arch"],
        Way::Deb => &["--into", "deb"],
        Way::Unknown => {
            println!("{}", by_hand(way, &new));
            return Ok(());
        }
    };
    if mac {
        println!("It is built on this Mac: a few minutes. You can go on with your work.");
    }
    if way == Way::Source {
        println!("The program of the release takes the place of the one that you built.");
    }
    let script = curl(&format!("https://raw.githubusercontent.com/{REPO}/v{new}/get.sh"))?;
    if !script.starts_with("#!") {
        return Err("the installer did not arrive".into());
    }
    let mut bash = Command::new("bash");
    bash.arg("-c").arg(&script).arg("get.sh").args(into).env("VAANAM_YES", "1");
    if !bash.status().map_err(|e| format!("bash: {e}"))?.success() {
        let kept = if installed(&exe) == numbers(HERE) { " Nothing changed: your version is still in its place." } else { "" };
        let hand = if way == Way::Installer { String::new() } else { format!("\n{}", by_hand(way, &new)) };
        return Err(format!("the installer stopped.{kept}{hand}"));
    }
    if installed(&exe) < numbers(&new) {
        return Err(format!("the installer ended, but {} is not version {new}", exe.display()));
    }
    let key = crate::keymap::pretty(&crate::keymap::first_key("new-window", mac), mac);
    println!("\nVaanam {new} is installed. A new window ({key}) has it.");
    println!("Windows that are open keep the old version until you close them.");
    Ok(())
}

/// `what`: "" installs, "check" only looks, "tab" installs in a tab that waits at the end.
pub fn run(what: &str) -> i32 {
    if !matches!(what, "" | "check" | "tab") {
        eprintln!("vaanam: --update or --update check, not {what:?}");
        return 2;
    }
    let code = match update(what == "check") {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("vaanam: {e}");
            1
        }
    };
    if what == "tab" {
        print!("\nEnter closes this tab. ");
        let _ = std::io::stdout().flush();
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbers_and_nothing_else() {
        assert_eq!(numbers("v0.10.2"), Some([0, 10, 2]));
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        for bad in ["", "v1", "1.2", "1.2.3.4", "1.2.x", "1..3", "1.2.3/../..", "1.2.+3", "v1.2.3-rc1"] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
        assert!(numbers(HERE).is_some());
    }

    #[test]
    fn the_answer_of_github() {
        assert_eq!(tag(r#"{"name":"x","tag_name":"v1.2.3"}"#).as_deref(), Some("1.2.3"));
        for bad in ["", "{}", r#"{"tag_name":7}"#, r#"{"tag_name":"v1.2.3;id"}"#, "<html>"] {
            assert_eq!(tag(bad), None, "{bad}");
        }
    }

    #[test]
    fn each_copy_is_updated_the_way_it_came() {
        let home = Path::new("/home/me");
        let linux = |p: &str| way(Path::new(p), home, false, &|t| t == "dpkg");
        assert_eq!(linux("/home/me/.local/bin/vaanam"), Way::Installer);
        assert_eq!(linux("/home/me/.local/share/vaanam/bin/vaanam-rs"), Way::Source);
        assert_eq!(linux("/usr/bin/vaanam"), Way::Deb);
        assert_eq!(way(Path::new("/usr/bin/vaanam"), home, false, &|_| true), Way::Pacman);
        assert_eq!(way(Path::new("/usr/bin/vaanam"), home, false, &|_| false), Way::Unknown);
        assert_eq!(linux("/home/me/vaanam/rust/app/target/release/vaanam-rs"), Way::Unknown);
        let mac = |p: &str| way(Path::new(p), home, true, &|_| true);
        assert_eq!(mac("/home/me/Applications/Vaanam.app/Contents/MacOS/Vaanam"), Way::Installer);
        assert_eq!(mac("/Applications/Vaanam.app/Contents/MacOS/Vaanam"), Way::Unknown);
        assert!(by_hand(Way::Deb, "1.2.3").contains("v1.2.3/vaanam_1.2.3_amd64.deb"));
    }

    #[test]
    fn a_wrong_word_is_an_error() {
        assert_eq!(run("now"), 2);
    }
}
