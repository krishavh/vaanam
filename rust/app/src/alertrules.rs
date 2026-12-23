//! Pure rules for when a finished command should alert the user.
//! No GTK, no clock, no network: the window passes in what it knows.

const DEFAULT_QUIET: &[&str] = &[
    "vim", "vi", "nvim", "nano", "emacs", "less", "more", "man", "top", "htop", "btop",
    "ssh", "mosh", "tmux", "screen", "watch", "tail", "journalctl", "python", "python3",
    "node", "irb", "psql", "mysql", "sqlite3", "bash", "zsh", "fish", "sh",
];

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub enum Alert {
    None,
    Toast,
    Desktop,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)]
pub struct AlertCfg {
    pub min_secs: u64,
    pub on_failure_secs: u64,
    pub desktop: bool,
    pub quiet: Vec<String>,
}

#[allow(dead_code)]
impl AlertCfg {
    pub fn defaults() -> Self {
        AlertCfg {
            min_secs: 10,
            on_failure_secs: 3,
            desktop: true,
            quiet: DEFAULT_QUIET.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn from_json(v: &serde_json::Value) -> Self {
        let mut cfg = Self::defaults();
        if let Some(x) = v.get("min_secs") {
            if let Some(n) = clamp_num(x) {
                cfg.min_secs = n;
            }
        }
        if let Some(x) = v.get("on_failure_secs") {
            if let Some(n) = clamp_num(x) {
                cfg.on_failure_secs = n;
            }
        }
        if let Some(x) = v.get("desktop") {
            if let Some(b) = x.as_bool() {
                cfg.desktop = b;
            }
        }
        if let Some(x) = v.get("quiet") {
            if let Some(arr) = x.as_array() {
                cfg.quiet = arr
                    .iter()
                    .filter_map(|e| e.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }
        cfg
    }
}

fn clamp_num(v: &serde_json::Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(n.min(86_400));
    }
    if let Some(f) = v.as_f64() {
        if f.is_nan() {
            return None;
        }
        if f <= 0.0 {
            return Some(0);
        }
        if f >= 86_400.0 {
            return Some(86_400);
        }
        return Some(f as u64);
    }
    None
}

#[allow(dead_code)]
pub struct Ended<'a> {
    pub command: &'a str,
    pub secs: u64,
    pub exit_code: Option<i32>,
    pub window_focused: bool,
    pub tab_active: bool,
    pub focus_sprint: bool,
}

#[allow(dead_code)]
pub fn decide(e: &Ended, cfg: &AlertCfg) -> Alert {
    let prog = program(e.command);
    if cfg.quiet.iter().any(|q| q == &prog) {
        return Alert::None;
    }
    if let Some(code) = e.exit_code {
        if code == 130 || code == 143 {
            return Alert::None;
        }
    }
    if e.window_focused && e.tab_active {
        return Alert::None;
    }
    let failed = matches!(e.exit_code, Some(c) if c != 0);
    let threshold = if failed {
        cfg.on_failure_secs
    } else {
        cfg.min_secs
    };
    if e.secs < threshold {
        return Alert::None;
    }
    let mut alert = if !e.window_focused {
        if cfg.desktop {
            Alert::Desktop
        } else {
            Alert::Toast
        }
    } else {
        Alert::Toast
    };
    if e.focus_sprint && !failed && alert == Alert::Desktop {
        alert = Alert::Toast;
    }
    alert
}

#[allow(dead_code)]
pub fn title(e: &Ended) -> String {
    let cmd = cut_command(&collapse(e.command), 40);
    let time = fmt_secs(e.secs);
    match e.exit_code {
        Some(0) => format!("DONE  \u{00b7}  {}  \u{00b7}  {}", cmd, time),
        Some(c) => format!("FAILED ({})  \u{00b7}  {}  \u{00b7}  {}", c, cmd, time),
        None => format!("ENDED  \u{00b7}  {}  \u{00b7}  {}", cmd, time),
    }
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut_command(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i == max_chars {
            // Latin text gets a space before the ellipsis; non-Latin scripts
            // keep it tight against the last glyph.
            if let Some(last) = out.chars().last() {
                if last.is_ascii() && !last.is_whitespace() {
                    out.push(' ');
                }
            }
            out.push('\u{2026}');
            return out;
        }
        out.push(ch);
    }
    out
}

#[allow(dead_code)]
pub fn program(command: &str) -> String {
    let words: Vec<&str> = command.split_whitespace().collect();
    let mut i = 0;
    let mut wrapper = "";
    while i < words.len() {
        let raw = words[i];
        i += 1;
        let word = raw.trim_matches(|c| c == '\'' || c == '"');
        if word.is_empty() {
            continue;
        }
        if word.starts_with('-') {
            if matches!(word, "-u" | "-g" | "-C" | "-p" | "-D" | "-U" | "-r") {
                i += 1;
            // -t takes an argument for most wrappers, but for ionice it is a bare flag.
            } else if word == "-t" && wrapper != "ionice" {
                i += 1;
            // -c takes an argument only for ionice; for exec/setsid/sudo it is a bare flag.
            } else if word == "-c" && wrapper == "ionice" {
                i += 1;
            // -S: for sudo it takes nothing, for env the command itself follows. Both: go on.
            } else if word == "-n" {
                if let Some(next) = words.get(i) {
                    if next.chars().all(|c| c.is_ascii_digit()) {
                        i += 1;
                    }
                }
            }
            continue;
        }
        if word.contains('=') && !word.starts_with('/') && !word.starts_with('.') {
            continue;
        }
        if matches!(
            word,
            "sudo" | "env" | "time" | "nice" | "command" | "exec" | "nohup" | "setsid"
                | "stdbuf" | "ionice"
        ) {
            wrapper = word;
            continue;
        }
        let trimmed = word.trim_end_matches('/');
        let base = trimmed.rsplit('/').next().unwrap_or(trimmed);
        return base.to_string();
    }
    String::new()
}

#[allow(dead_code)]
pub fn fmt_secs(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ended<'a>(
        command: &'a str,
        secs: u64,
        exit_code: Option<i32>,
        window_focused: bool,
        tab_active: bool,
        focus_sprint: bool,
    ) -> Ended<'a> {
        Ended {
            command,
            secs,
            exit_code,
            window_focused,
            tab_active,
            focus_sprint,
        }
    }

    #[test]
    fn fmt_secs_seconds() {
        assert_eq!(fmt_secs(0), "0s");
        assert_eq!(fmt_secs(59), "59s");
    }

    #[test]
    fn fmt_secs_minutes() {
        assert_eq!(fmt_secs(60), "1m 00s");
        assert_eq!(fmt_secs(125), "2m 05s");
        assert_eq!(fmt_secs(3599), "59m 59s");
    }

    #[test]
    fn fmt_secs_hours() {
        assert_eq!(fmt_secs(3600), "1h 00m");
        assert_eq!(fmt_secs(93_780), "26h 03m");
    }

    #[test]
    fn program_skips_wrappers() {
        assert_eq!(program("sudo -E env A=1 /usr/bin/make -j4"), "make");
    }

    #[test]
    fn program_plain() {
        assert_eq!(program("cargo build --release"), "cargo");
    }

    #[test]
    fn program_var_prefix() {
        assert_eq!(program("FOO=bar BAZ=1 ls -la"), "ls");
    }

    #[test]
    fn program_empty() {
        assert_eq!(program(""), "");
        assert_eq!(program("   "), "");
    }

    #[test]
    fn program_path() {
        assert_eq!(program("/usr/bin/python3 script.py"), "python3");
    }

    #[test]
    fn program_time_nice() {
        assert_eq!(program("time nice make"), "make");
    }

    #[test]
    fn program_sudo_n_and_u() {
        assert_eq!(program("sudo -n make"), "make");
        assert_eq!(program("sudo -u root make"), "make");
        assert_eq!(program("nice -n 10 make"), "make");
    }

    #[test]
    fn program_sudo_dash_s_no_arg() {
        assert_eq!(program("sudo -S make"), "make");
        assert_eq!(program("env -S make"), "make");
    }

    // review-fix: -c is a bare flag for exec and setsid, not ionice
    #[test]
    fn program_dash_c_bare_flag() {
        assert_eq!(program("exec -c make"), "make");
        assert_eq!(program("setsid -c make"), "make");
        assert_eq!(program("sudo -c make"), "make");
        assert_eq!(program("ionice -c 3 make"), "make");
        assert_eq!(program("ionice -t -c 3 make"), "make");
    }

    #[test]
    fn program_skips_more_wrappers() {
        assert_eq!(program("command vim notes.txt"), "vim");
        assert_eq!(program("nohup make -j4"), "make");
        assert_eq!(program("exec ls -la"), "ls");
        assert_eq!(program("setsid sleep 5"), "sleep");
        assert_eq!(program("stdbuf -oL make"), "make");
        assert_eq!(program("ionice -c3 make"), "make");
    }

    #[test]
    fn decide_quiet_program() {
        let cfg = AlertCfg::defaults();
        let e = ended("vim notes.txt", 60, Some(0), false, false, false);
        assert_eq!(decide(&e, &cfg), Alert::None);
    }

    #[test]
    fn decide_exit_130_and_143() {
        let cfg = AlertCfg::defaults();
        let e130 = ended("sleep 100", 60, Some(130), false, false, false);
        let e143 = ended("sleep 100", 60, Some(143), false, false, false);
        assert_eq!(decide(&e130, &cfg), Alert::None);
        assert_eq!(decide(&e143, &cfg), Alert::None);
    }

    #[test]
    fn decide_focused_and_active() {
        let cfg = AlertCfg::defaults();
        let e = ended("cargo build", 60, Some(0), true, true, false);
        assert_eq!(decide(&e, &cfg), Alert::None);
    }

    #[test]
    fn decide_too_short_success() {
        let cfg = AlertCfg::defaults();
        let short = ended("cargo build", 9, Some(0), false, false, false);
        let exact = ended("cargo build", 10, Some(0), false, false, false);
        assert_eq!(decide(&short, &cfg), Alert::None);
        assert_eq!(decide(&exact, &cfg), Alert::Desktop);
    }

    #[test]
    fn decide_failure_threshold() {
        let cfg = AlertCfg::defaults();
        let short = ended("make test", 2, Some(2), false, false, false);
        let exact = ended("make test", 3, Some(2), false, false, false);
        assert_eq!(decide(&short, &cfg), Alert::None);
        assert_eq!(decide(&exact, &cfg), Alert::Desktop);
    }

    #[test]
    fn decide_unknown_exit_uses_min() {
        let cfg = AlertCfg::defaults();
        let short = ended("ls", 9, None, false, false, false);
        let exact = ended("ls", 10, None, false, false, false);
        assert_eq!(decide(&short, &cfg), Alert::None);
        assert_eq!(decide(&exact, &cfg), Alert::Desktop);
    }

    #[test]
    fn decide_desktop_disabled() {
        let mut cfg = AlertCfg::defaults();
        cfg.desktop = false;
        let e = ended("cargo build", 60, Some(0), false, false, false);
        assert_eq!(decide(&e, &cfg), Alert::Toast);
    }

    #[test]
    fn decide_focused_other_tab() {
        let cfg = AlertCfg::defaults();
        let e = ended("cargo build", 60, Some(0), true, false, false);
        assert_eq!(decide(&e, &cfg), Alert::Toast);
    }

    #[test]
    fn decide_focus_sprint_success() {
        let cfg = AlertCfg::defaults();
        let e = ended("cargo build", 60, Some(0), false, false, true);
        assert_eq!(decide(&e, &cfg), Alert::Toast);
    }

    #[test]
    fn decide_focus_sprint_failure() {
        let cfg = AlertCfg::defaults();
        let e = ended("make test", 60, Some(2), false, false, true);
        assert_eq!(decide(&e, &cfg), Alert::Desktop);
        let mut cfg2 = AlertCfg::defaults();
        cfg2.desktop = false;
        assert_eq!(decide(&e, &cfg2), Alert::Toast);
    }

    #[test]
    fn decide_quiet_replaced() {
        let mut cfg = AlertCfg::defaults();
        cfg.quiet = vec!["foo".to_string()];
        let e = ended("vim notes.txt", 60, Some(0), false, false, false);
        assert_eq!(decide(&e, &cfg), Alert::Desktop);
    }

    #[test]
    fn title_done() {
        let e = ended("cargo build", 125, Some(0), false, false, false);
        assert_eq!(title(&e), "DONE  \u{00b7}  cargo build  \u{00b7}  2m 05s");
    }

    #[test]
    fn title_failed() {
        let e = ended("make test", 14, Some(2), false, false, false);
        assert_eq!(title(&e), "FAILED (2)  \u{00b7}  make test  \u{00b7}  14s");
    }

    #[test]
    fn title_ended_unknown() {
        let e = ended("ls", 5, None, false, false, false);
        assert_eq!(title(&e), "ENDED  \u{00b7}  ls  \u{00b7}  5s");
    }

    #[test]
    fn title_cut_long_ascii() {
        let cmd = "a".repeat(50);
        let e = ended(&cmd, 5, Some(0), false, false, false);
        let t = title(&e);
        assert!(t.contains(&format!("{} \u{2026}", "a".repeat(40))));
        assert!(!t.contains(&"a".repeat(41)));
    }

    #[test]
    fn title_cut_tamil() {
        let cmd: String = "\u{0b85}".repeat(50);
        let e = ended(&cmd, 5, Some(0), false, false, false);
        let t = title(&e);
        let expected = format!("DONE  \u{00b7}  {}\u{2026}  \u{00b7}  5s", "\u{0b85}".repeat(40));
        assert_eq!(t, expected);
    }

    #[test]
    fn title_exact_40_no_ellipsis() {
        let cmd = "b".repeat(40);
        let e = ended(&cmd, 5, Some(0), false, false, false);
        let t = title(&e);
        assert!(!t.contains('\u{2026}'));
        assert!(t.contains(&cmd));
    }

    #[test]
    fn title_collapses_whitespace() {
        let e = ended("make\n   test", 5, Some(0), false, false, false);
        assert_eq!(title(&e), "DONE  \u{00b7}  make test  \u{00b7}  5s");
    }

    #[test]
    fn from_json_wrong_types() {
        let v = json!({
            "min_secs": "abc",
            "on_failure_secs": true,
            "desktop": "yes",
            "quiet": "vim"
        });
        let cfg = AlertCfg::from_json(&v);
        assert_eq!(cfg, AlertCfg::defaults());
    }

    #[test]
    fn from_json_clamps() {
        let v = json!({
            "min_secs": -5,
            "on_failure_secs": 999999,
            "desktop": false
        });
        let cfg = AlertCfg::from_json(&v);
        assert_eq!(cfg.min_secs, 0);
        assert_eq!(cfg.on_failure_secs, 86_400);
        assert!(!cfg.desktop);

        let v2 = json!({ "min_secs": 5.7 });
        let cfg2 = AlertCfg::from_json(&v2);
        assert_eq!(cfg2.min_secs, 5);
    }

    #[test]
    fn from_json_valid_and_quiet_replaced() {
        let v = json!({
            "min_secs": 20,
            "on_failure_secs": 5,
            "desktop": false,
            "quiet": ["foo", "bar"]
        });
        let cfg = AlertCfg::from_json(&v);
        assert_eq!(cfg.min_secs, 20);
        assert_eq!(cfg.on_failure_secs, 5);
        assert!(!cfg.desktop);
        assert_eq!(cfg.quiet, vec!["foo".to_string(), "bar".to_string()]);
    }

    #[test]
    fn from_json_quiet_empty_and_mixed() {
        let v = json!({ "quiet": [] });
        assert!(AlertCfg::from_json(&v).quiet.is_empty());

        let v2 = json!({ "quiet": ["foo", 3, "bar"] });
        assert_eq!(
            AlertCfg::from_json(&v2).quiet,
            vec!["foo".to_string(), "bar".to_string()]
        );
    }

    #[test]
    fn from_json_non_object() {
        let v = json!(null);
        assert_eq!(AlertCfg::from_json(&v), AlertCfg::defaults());
        let v2 = json!([1, 2, 3]);
        assert_eq!(AlertCfg::from_json(&v2), AlertCfg::defaults());
    }
}
