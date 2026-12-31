//! Shell hook for a shell on another computer (ssh, container, sudo, tmux).
//! Pure module: no GTK. Builds one-line hooks, the ssh bootstrap and the ssh argv.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Shell kinds that have a hook.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sh {
    Bash,
    Zsh,
    Fish,
}

/// Base name of a shell path, without a leading '-'.
pub fn sh_of(name: &str) -> Option<Sh> {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let base = base.trim_start_matches('-');
    if base == "bash" || base.starts_with("bash-") {
        Some(Sh::Bash)
    } else if base == "zsh" || base.starts_with("zsh-") {
        Some(Sh::Zsh)
    } else if base == "fish" || base.starts_with("fish-") {
        Some(Sh::Fish)
    } else {
        None
    }
}

/// One line that teaches a running shell. Starts with a space so it stays out of history.
pub fn teach_line(sh: Option<Sh>) -> String {
    match sh {
        Some(Sh::Bash) => format!(" eval {}", sq(BASH)),
        Some(Sh::Zsh) => format!(" eval {}", sq(ZSH)),
        Some(Sh::Fish) => format!(" eval {}", fish_sq(FISH)),
        None => format!(
            " test -n \"$BASH_VERSION\" && eval {}; test -n \"$ZSH_VERSION\" && eval {}; test -n \"$FISH_VERSION\" && eval {}",
            sq(BASH),
            sq(ZSH),
            fish_sq(FISH)
        ),
    }
}

/// Put a text in single quotes for fish: `\` -> `\\` and `'` -> `\'`.
fn fish_sq(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(ch),
        }
    }
    out.push('\'');
    out
}

/// Put a text in single quotes, with '\'' for a quote.
fn sq(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

// ---------------------------------------------------------------------------
// Hooks: one line, printable ASCII, no single quote, at most 1300 bytes.
// ---------------------------------------------------------------------------

const BASH: &str = r#"if [ -z "$_vt" ]; then _vt=1;_vg=$RANDOM;_vn=0;_vk=0;_vo=0;_vT=0;_vhn=0;_vl=;_vx=x;_vold=${_vold:-0};((BASH_VERSINFO[0]*100+BASH_VERSINFO[1]<404))&&_vold=1;_ve(){ local s=$1;s=${s:0:700};s=${s//\\/\\\\};s=${s//;/\\s};s=${s//[[:cntrl:]]/ };_ve=$s;};_vw(){ local t; if [ -n "$TMUX" ]; then t="\033Ptmux;\033\033]666;%s\033\033\134\033\134"; else t="\033]666;%s\033\134"; fi; printf "$t" "$1";};_vh(){ local h n l; h=$(HISTTIMEFORMAT= builtin history 1); h=${h#"${h%%[![:space:]]*}"}; n=${h%%[[:space:]]*}; n=${n%\*}; l=${h#"$n"}; l=${l:2}; if [ "$n" = "${_vhn:-}" ]; then l=; fi; case $l in " "*) l=;; esac; _vhn=$n; _vl=$l;};_vb(){ _vh;_ve "$_vl";_vw "vte.ext.vaanam.pre=~${_vg}:${_vn}|${_ve}";};_vq(){ local e=$?; _vh; if [ "$_vo" = 1 ]; then local ms=-1; if [ -n "${_vT:-}" ]; then local t; if [ "$EPOCHREALTIME" ]; then t=$(( ${EPOCHREALTIME/[.,]/} / 1000 )); else t=$(( SECONDS * 1000 )); fi; ms=$(( t - _vT )); fi; _ve "$_vl"; _vw "vte.ext.vaanam.post=~${_vg}:${_vn}|${e}|${ms}|${_ve}"; _vo=0; elif [ "$_vold" = 1 ]; then if [ -n "$_vl" ]; then _vn=$((_vn+1)); _ve "$_vl"; _vw "vte.ext.vaanam.post=~${_vg}:${_vn}|${e}|-1|${_ve}"; fi; fi; _vk=$((_vk+1)); local h=${HOSTNAME:-$HOST}; _ve "$h"; local hh=$_ve; _ve "$PWD"; _vw "vte.ext.vaanam.prompt=~${_vg}:${_vk}|${hh}|${_ve}"; return $e;};_vh;if [ "$_vold" = 0 ]; then if [ "$EPOCHREALTIME" ]; then _vnow="\${EPOCHREALTIME/[.,]/}/1000"; else _vnow="SECONDS*1000"; fi; PS0="\${_vx:\$((_vo=1,_vT=${_vnow},_vn+=1,0)):0}\$(_vb)$PS0"; fi;_vpc=$(declare -p PROMPT_COMMAND 2>/dev/null); case $_vpc in "declare -a"*) PROMPT_COMMAND=(_vq "${PROMPT_COMMAND[@]}");; *) PROMPT_COMMAND="\${_vt:+_vq}${PROMPT_COMMAND:+;$PROMPT_COMMAND}";; esac; unset _vpc; fi"#;

const ZSH: &str = r#"if [ -z "$_vt" ]; then _vt=1;_vg=$RANDOM;_vn=0;_vk=0;_vo=0;_vT=0;_vl=;_ve(){ emulate -L zsh; local s=$1;s=${s[1,700]};s=${s//\\/\\\\};s=${s//;/\\s};s=${s//[[:cntrl:]]/ };_ve=$s;};_vw(){ local t; if [[ -n "$TMUX" ]]; then t="\033Ptmux;\033\033]666;%s\033\033\134\033\134"; else t="\033]666;%s\033\134"; fi; printf "$t" "$1";};_vb(){ emulate -L zsh; local line=$1; _vn=$((_vn+1)); _vT=$EPOCHREALTIME; if [[ $line == " "* ]]; then line=; fi; _vl=$line; _ve "$line"; _vw "vte.ext.vaanam.pre=~${_vg}:${_vn}|${_ve}"; _vo=1;};_vq(){ local e=$?; emulate -L zsh; if [[ $_vo == 1 ]]; then local ms=-1; if [[ -n $_vT ]]; then local d=$(( EPOCHREALTIME - _vT )); printf -v ms "%.0f" $(( d * 1000 )); fi; _ve "$_vl"; _vw "vte.ext.vaanam.post=~${_vg}:${_vn}|${e}|${ms}|${_ve}"; _vo=0; fi; _vk=$((_vk+1)); local h=${HOSTNAME:-$HOST}; _ve "$h"; local hh=$_ve; _ve "$PWD"; _vw "vte.ext.vaanam.prompt=~${_vg}:${_vk}|${hh}|${_ve}"; return $e;};zmodload zsh/datetime 2>/dev/null;typeset -ga precmd_functions preexec_functions;precmd_functions=(_vq ${precmd_functions});preexec_functions=(${preexec_functions} _vb); fi"#;

const FISH: &str = r#"if not set -q _vt;set -g _vt 1;set -g _vg (random);set -g _vn 0;set -g _vk 0;set -g _vo 0;set -g _vl "";function _ve;set -l s $argv[1];set s (string sub -l 700 -- $s);set s (string replace -a "\\" "\\\\" -- $s);set s (string replace -a ";" "\\s" -- $s);set s (string replace -ra "[[:cntrl:]]" " " -- $s);set -g _ve $s;end;function _vw;if test -n "$TMUX";printf "\033Ptmux;\033\033]666;%s\033\033\134\033\134" $argv[1];else;printf "\033]666;%s\033\134" $argv[1];end;end;function _vb --on-event fish_preexec;set -l line $argv[1];set -g _vn (math $_vn + 1);if string match -q " *" -- $line;set line "";end;set -g _vl $line;_ve $line;_vw "vte.ext.vaanam.pre=~$_vg:$_vn|$_ve";set -g _vo 1;end;function _vq --on-event fish_postexec;set -l e $status;set -l line $argv[1];if test "$_vo" = 1;set -l ms $CMD_DURATION;_ve $line;_vw "vte.ext.vaanam.post=~$_vg:$_vn|$e|$ms|$_ve";set -g _vo 0;end;end;function _vk --on-event fish_prompt;set -g _vk (math $_vk + 1);set -l h $hostname;if test -z "$h";set h (hostname);end;_ve $h;set -l hh $_ve;_ve $PWD;_vw "vte.ext.vaanam.prompt=~$_vg:$_vk|$hh|$_ve";end;end"#;

// ---------------------------------------------------------------------------
// ssh bootstrap
// ---------------------------------------------------------------------------

/// The command that the login shell on the far side reads with -c.
pub fn bootstrap() -> String {
    let bash_hook = format!(
        "unset VAANAM_HOOK; export -n PROMPT_COMMAND; PROMPT_COMMAND=${{PROMPT_COMMAND//eval \\\"\\$VAANAM_HOOK\\\"/}}; PROMPT_COMMAND=${{PROMPT_COMMAND#;}}; PROMPT_COMMAND=${{PROMPT_COMMAND%;}}; {};_vq",
        BASH
    );
    let script = format!(
        "s=${{SHELL:-/bin/sh}}; n=${{s##*/}}; case $n in bash*) VAANAM_HOOK={}; export VAANAM_HOOK; PROMPT_COMMAND='eval \"$VAANAM_HOOK\"'; export PROMPT_COMMAND; exec \"$s\" -l;; fish*) VAANAM_HOOK={}; exec \"$s\" -l -C \"$VAANAM_HOOK\";; *) exec \"$s\" -l;; esac",
        sq(&bash_hook),
        sq(FISH)
    );
    format!("exec sh -c {}", sq(&script))
}

/// Run `vaanam ssh`. Replaces this process on success; returns 127 on failure.
pub fn run_ssh(base: &[String], args: &[String]) -> i32 {
    if args.is_empty() || args.first().map(|s| s.as_str()) == Some("--help") {
        println!("vaanam ssh [SSH OPTIONS] HOST [COMMAND]");
        println!("Your own ssh, with the shell marks on the far side (bash, fish).");
        println!("zsh and others get a normal login: use the action Teach this shell there.");
        println!("All ssh options are passed through unchanged.");
        return 0;
    }
    let argv = ssh_argv(base, args);
    let Some(prog) = argv.first() else {
        eprintln!("vaanam ssh: empty command");
        return 127;
    };
    let mut cmd = Command::new(prog);
    cmd.args(&argv[1..]);
    let err = cmd.exec();
    eprintln!("vaanam ssh: {}: {}", prog, err);
    127
}

/// Build the ssh argument list. Adds -t and the bootstrap when a remote shell is possible.
pub fn ssh_argv(base: &[String], args: &[String]) -> Vec<String> {
    let mut out = base.to_vec();
    if !needs_bootstrap(args) {
        out.extend_from_slice(args);
        return out;
    }
    out.push("-t".to_string());
    out.extend_from_slice(args);
    out.push(bootstrap());
    out
}

fn needs_bootstrap(args: &[String]) -> bool {
    let mut i = 0;
    let mut dest = false;
    let mut remote = false;
    let mut end = false;
    while i < args.len() {
        let a = &args[i];
        if !end && a == "--" {
            end = true;
            i += 1;
            continue;
        }
        if !end && a.starts_with('-') && a.len() > 1 {
            let bytes = a.as_bytes();
            let mut j = 1;
            while j < bytes.len() {
                let c = bytes[j] as char;
                if c == 'N' || c == 'f' || c == 'n' || c == 'T' || c == 'W' || c == 'O' || c == 'Q' || c == 'G' || c == 'V' || c == 's' {
                    return false;
                }
                if "Bb cDEeFIiJLl mOoPpQR S Ww".contains(c) {
                    // value may be in the same word or the next one
                    if j + 1 >= bytes.len() {
                        i += 1;
                    }
                    break;
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        if !dest {
            dest = true;
        } else {
            remote = true;
        }
        i += 1;
    }
    dest && !remote
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn ascii_one_line(s: &str) -> bool {
        !s.contains('\n') && !s.contains('\r') && s.bytes().all(|b| (0x20..=0x7e).contains(&b))
    }

    fn events<'a>(stdout: &'a str, name: &str) -> Vec<&'a str> {
        let mut out = Vec::new();
        let pat = format!("{}=", name);
        let mut rest = stdout;
        while let Some(i) = rest.find(&pat) {
            let after = &rest[i + pat.len()..];
            if let Some(end) = after.find("\u{1b}\\") {
                out.push(&after[..end]);
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
        out
    }

    #[test]
    fn hooks_are_one_line_ascii_and_small() {
        for h in [BASH, ZSH, FISH] {
            assert!(ascii_one_line(h), "hook is not one printable ASCII line");
            assert!(!h.contains('\''), "hook has a single quote");
            assert!(h.len() <= 1700, "hook too long: {}", h.len());
            assert!(!h.ends_with('\\'), "hook ends with a backslash");
        }
    }

    #[test]
    fn teach_lines_are_one_line_ascii_and_small() {
        for sh in [Some(Sh::Bash), Some(Sh::Zsh), Some(Sh::Fish), None] {
            let line = teach_line(sh);
            assert!(ascii_one_line(&line), "teach line is not one printable ASCII line");
            assert!(line.starts_with(' '), "teach line must start with a space");
            assert!(line.len() < 4096, "teach line too long: {}", line.len());
        }
    }

    #[test]
    fn sh_of_names() {
        assert_eq!(sh_of("/bin/bash"), Some(Sh::Bash));
        assert_eq!(sh_of("-bash"), Some(Sh::Bash));
        assert_eq!(sh_of("bash-5.2"), Some(Sh::Bash));
        assert_eq!(sh_of("/bin/zsh"), Some(Sh::Zsh));
        assert_eq!(sh_of("-zsh"), Some(Sh::Zsh));
        assert_eq!(sh_of("/usr/bin/fish"), Some(Sh::Fish));
        assert_eq!(sh_of("fish-3"), Some(Sh::Fish));
        assert_eq!(sh_of("/bin/sh"), None);
    }

    #[test]
    fn sq_quotes() {
        assert_eq!(sq("a'b"), "'a'\\''b'");
        assert_eq!(sq("plain"), "'plain'");
    }

    #[test]
    fn ssh_argv_cases() {
        let base = vec!["ssh".to_string()];
        let boot = bootstrap();
        let a = ssh_argv(&base, &["prod1".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-t".to_string(), "prod1".to_string(), boot.clone()]);

        let a = ssh_argv(&base, &["-p".to_string(), "2222".to_string(), "me@prod1".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-t".to_string(), "-p".to_string(), "2222".to_string(), "me@prod1".to_string(), boot.clone()]);

        let a = ssh_argv(&base, &["prod1".to_string(), "uptime".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "prod1".to_string(), "uptime".to_string()]);

        let a = ssh_argv(&base, &["-N".to_string(), "-L".to_string(), "80:localhost:80".to_string(), "prod1".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-N".to_string(), "-L".to_string(), "80:localhost:80".to_string(), "prod1".to_string()]);

        let a = ssh_argv(&base, &["-tp22".to_string(), "prod1".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-t".to_string(), "-tp22".to_string(), "prod1".to_string(), boot.clone()]);

        let a = ssh_argv(&base, &[]);
        assert_eq!(a, vec!["ssh".to_string()]);

        let a = ssh_argv(&base, &["-V".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-V".to_string()]);

        let a = ssh_argv(&base, &["prod1".to_string(), "-p".to_string(), "22".to_string()]);
        assert_eq!(a, vec!["ssh".to_string(), "-t".to_string(), "prod1".to_string(), "-p".to_string(), "22".to_string(), boot.clone()]);
    }

    #[test]
    fn bootstrap_is_small_and_syntax_ok() {
        let b = bootstrap();
        assert!(b.len() < 4096, "bootstrap too long: {}", b.len());
        assert!(ascii_one_line(&b), "bootstrap is not one printable ASCII line");
        if Path::new("/bin/sh").exists() {
            let out = Command::new("/bin/sh").arg("-n").arg("-c").arg(&b).output().unwrap();
            assert!(out.status.success(), "sh -n failed: {}", String::from_utf8_lossy(&out.stderr));
        }
    }

    #[test]
    fn bash_syntax_check() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let line = teach_line(Some(Sh::Bash));
        let out = Command::new("/bin/bash").arg("-n").arg("-c").arg(&line).output().unwrap();
        assert!(out.status.success(), "bash -n failed: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn real_bash_hook() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_farhook_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let line = teach_line(Some(Sh::Bash));
        let mut child = Command::new("/bin/bash")
            .arg("--norc")
            .arg("--noprofile")
            .arg("-i")
            .env_remove("HISTFILE")
            .env_remove("TMUX")
            .env("HISTCONTROL", "")
            .env("HOME", &dir)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(format!("{}\ntrue\nfalse\n echo private\nexit\n", line).as_bytes()).unwrap();
        }
        let start = Instant::now();
        let out = loop {
            match child.try_wait().unwrap() {
                Some(_) => break child.wait_with_output().unwrap(),
                None => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        panic!("bash hook test timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=~"), "missing post: {}", stdout);
        assert!(stdout.contains("|1|") && stdout.contains("false"), "missing false post: {}", stdout);
        assert!(stdout.contains("|0|") && stdout.contains("true"), "missing true post: {}", stdout);
        assert!(stdout.contains("vte.ext.vaanam.prompt=~"), "missing prompt: {}", stdout);
        let plain = dir.to_string_lossy().to_string();
        let canon = fs::canonicalize(&dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| plain.clone());
        assert!(
            stdout.contains(&plain) || stdout.contains(&canon),
            "missing folder: {}",
            stdout
        );
        for part in stdout.split("\u{1b}]666;").skip(1) {
            let ev = part.split("\u{1b}\\").next().unwrap_or("");
            assert!(!ev.contains("private"), "private command leaked: {}", ev);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_hook_tmux_wraps() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_farhook_tmux_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let line = teach_line(Some(Sh::Bash));
        let mut child = Command::new("/bin/bash")
            .arg("--norc")
            .arg("--noprofile")
            .arg("-i")
            .env_remove("HISTFILE")
            .env("TMUX", "x")
            .env("HISTCONTROL", "")
            .env("HOME", &dir)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(format!("{}\ntrue\nexit\n", line).as_bytes()).unwrap();
        }
        let start = Instant::now();
        let out = loop {
            match child.try_wait().unwrap() {
                Some(_) => break child.wait_with_output().unwrap(),
                None => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        panic!("bash tmux hook test timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("\u{1b}Ptmux;\u{1b}\u{1b}]666;vte.ext.vaanam.post=~"), "missing tmux wrapper: {}", stdout);
        assert!(stdout.contains("\u{1b}\u{1b}\\\u{1b}\\"), "missing tmux end: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hook_loaded_twice_one_post() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_farhook_twice_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let line = teach_line(Some(Sh::Bash));
        let mut child = Command::new("/bin/bash")
            .arg("--norc")
            .arg("--noprofile")
            .arg("-i")
            .env_remove("HISTFILE")
            .env_remove("TMUX")
            .env("HISTCONTROL", "")
            .env("HOME", &dir)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(format!("{}\n{}\ntrue\nexit\n", line, line).as_bytes()).unwrap();
        }
        let start = Instant::now();
        let out = loop {
            match child.try_wait().unwrap() {
                Some(_) => break child.wait_with_output().unwrap(),
                None => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        panic!("bash twice hook test timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let posts = events(&stdout, "vte.ext.vaanam.post");
        let true_posts = posts
            .iter()
            .filter(|p| p.splitn(4, '|').nth(3) == Some("true"))
            .count();
        assert_eq!(true_posts, 1, "expected one true post, got {}: {}", true_posts, stdout);
        let prompts = events(&stdout, "vte.ext.vaanam.prompt");
        let mut ks: Vec<String> = prompts
            .iter()
            .filter_map(|p| {
                let body = p.strip_prefix('~')?;
                let (_, rest) = body.split_once(':')?;
                let k = rest.split('|').next()?;
                Some(k.to_string())
            })
            .collect();
        let total = ks.len();
        ks.sort();
        ks.dedup();
        assert_eq!(ks.len(), total, "duplicate prompt number: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_old_mode() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_farhook_old_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let line = teach_line(Some(Sh::Bash));
        let mut child = Command::new("/bin/bash")
            .arg("--norc")
            .arg("--noprofile")
            .arg("-i")
            .env_remove("HISTFILE")
            .env_remove("TMUX")
            .env("HISTCONTROL", "")
            .env("HOME", &dir)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(format!("_vold=1\n{}\nfalse\nexit\n", line).as_bytes()).unwrap();
        }
        let start = Instant::now();
        let out = loop {
            match child.try_wait().unwrap() {
                Some(_) => break child.wait_with_output().unwrap(),
                None => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        panic!("bash old hook test timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=~"), "missing post: {}", stdout);
        assert!(stdout.contains("|1|-1|"), "missing old post: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bootstrap_bash() {
        if !Path::new("/bin/bash").exists() || !Path::new("/bin/sh").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_farhook_boot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".bash_profile"), "MARK=from-profile\n").unwrap();
        let boot = bootstrap().replace("exec \"$s\" -l", "exec \"$s\" -l -i");
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(&boot)
            .env("SHELL", "/bin/bash")
            .env("HOME", &dir)
            .env_remove("HISTFILE")
            .env_remove("TMUX")
            .env_remove("VTE_VERSION")
            .env("HISTCONTROL", "")
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"false\necho $MARK\ndeclare -p PROMPT_COMMAND\nenv\nexit\n").unwrap();
        }
        let start = Instant::now();
        let out = loop {
            match child.try_wait().unwrap() {
                Some(_) => break child.wait_with_output().unwrap(),
                None => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let _ = child.kill();
                        panic!("bootstrap test timed out");
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("from-profile"), "profile not loaded: {}", stdout);
        let posts = events(&stdout, "vte.ext.vaanam.post");
        let false_post = posts.iter().find(|p| {
            let mut parts = p.splitn(4, '|');
            let _ = parts.next();
            let exit = parts.next();
            let _ = parts.next();
            let line = parts.next();
            exit == Some("1") && line == Some("false")
        });
        assert!(false_post.is_some(), "missing false post: {}", stdout);
        let first_prompt = stdout.find("vte.ext.vaanam.prompt=~").unwrap_or(usize::MAX);
        let first_post = stdout.find("vte.ext.vaanam.post=~").unwrap_or(usize::MAX);
        assert!(first_prompt < first_post, "first prompt must come before post: {}", stdout);
        for l in stdout.lines() {
            assert!(!l.starts_with("VAANAM_HOOK="), "VAANAM_HOOK still exported: {}", l);
            assert!(!l.starts_with("PROMPT_COMMAND="), "PROMPT_COMMAND still exported: {}", l);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn events_end_with_st() {
        for h in [BASH, ZSH, FISH] {
            assert!(!h.contains("\\a"), "hook still ends with BEL");
        }
    }
}
