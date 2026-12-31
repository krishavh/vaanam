//! `vaanam --update`: the newest version, in the place of this one. The installer of the web page does the work, so
//! there is one way to install and not two. The window asks for the newest number once a day (updateglue.rs), nothing more.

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

// ---- for the button in the window (updateglue.rs)

const DAY: u64 = 24 * 3600;

fn kept_path() -> PathBuf {
    crate::focus_data_dir().join("update.json")
}

/// Written before a restart: the next window says that it is the new version.
pub fn mark_path() -> PathBuf {
    crate::focus_data_dir().join("restart.mark")
}

/// True once after a restart of the update button.
pub fn restarted() -> bool {
    std::fs::remove_file(mark_path()).is_ok()
}

fn kept(text: &str, now: u64) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let t = v.get("t")?.as_u64()?;
    let [a, b, c] = numbers(v.get("newest")?.as_str()?)?;
    (t <= now && now - t < DAY).then(|| format!("{a}.{b}.{c}"))
}

/// The number of the newest release: at most one question to GitHub a day for all windows, unless `now` is wanted.
pub fn newest(at_once: bool) -> Result<String, String> {
    if let Ok(v) = std::env::var("VAANAM_TEST_NEWEST") {
        return Ok(v);
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if !at_once {
        if let Some(v) = std::fs::read_to_string(kept_path()).ok().and_then(|s| kept(&s, t)) {
            return Ok(v);
        }
    }
    let new = tag(&curl(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?).ok_or("no version in the answer")?;
    if let Some(dir) = kept_path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(kept_path(), serde_json::json!({"t": t, "newest": new}).to_string());
    Ok(new)
}

pub fn newer(version: &str) -> bool {
    numbers(version) > numbers(HERE)
}

/// The version of the program that is in our place now.
pub fn on_disk() -> Option<String> {
    let [a, b, c] = installed(&crate::os::exe().ok()?)?;
    Some(format!("{a}.{b}.{c}"))
}

/// Start the program again, a moment after this one ended. A Mac app starts through `open`, so that it comes to the front.
pub fn start_after_us(exe: &Path) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).filter(|_| crate::os::is_mac());
    let quick_arg = if crate::quick::is_quick() { "--quick" } else { "" };
    let mut sh = Command::new("/bin/sh");
    sh.arg("-c").arg("sleep 0.8; if [ -n \"$2\" ] && [ -n \"$3\" ] && open -n \"$2\" --args $3; then exit 0; fi; if [ -n \"$2\" ] && [ -z \"$3\" ] && open -n \"$2\"; then exit 0; fi; exec \"$1\" $3").arg("vaanam-restart").arg(exe);
    sh.arg(app.map(|p| p.as_os_str()).unwrap_or_default());
    sh.arg(quick_arg);
    for name in ["VAANAM_RESTORE", "VAANAM_TEST_NEWEST"] {
        sh.env_remove(name);
    }
    sh.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // SAFETY: setsid is safe between fork and exec; the new process must not end with our session.
    unsafe {
        sh.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    sh.spawn().map(|_| ())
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
    println!("\nVaanam {new} is installed. Press Restart at the top of the window: your tabs, shells and programs go on.");
    println!("A new window ({key}) has it too. A window of 0.9.4 or older has no button: close it and open it again.");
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
    fn the_answer_of_today_is_kept_for_a_day() {
        let text = r#"{"t": 1000, "newest": "1.2.3"}"#;
        assert_eq!(kept(text, 1000 + DAY - 1).as_deref(), Some("1.2.3"));
        assert_eq!(kept(text, 1000 + DAY), None);
        assert_eq!(kept(text, 10), None, "a clock that went back asks again");
        assert_eq!(kept(r#"{"t": 1000, "newest": "1.2;id"}"#, 1000), None);
        assert_eq!(kept("", 0), None);
        assert!(newer("99.0.0") && !newer(HERE) && !newer("0.1.0") && !newer("x"));
    }

    #[test]
    fn a_wrong_word_is_an_error() {
        assert_eq!(run("now"), 2);
    }
}
