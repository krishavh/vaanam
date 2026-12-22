//! Shell integration: builds bash/zsh start-up with hooks and parses the events.
//! Pure module: no GTK. The window writes the files and reads VTE termprops.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[allow(dead_code)] // read by the window once shell integration is wired in
pub const PROP_PRE: &str = "vte.ext.vaanam.pre";
#[allow(dead_code)] // read by the window once shell integration is wired in
pub const PROP_POST: &str = "vte.ext.vaanam.post";
#[allow(dead_code)] // read by the window once shell integration is wired in
pub const PROP_PROMPT: &str = "vte.ext.vaanam.prompt";

#[allow(dead_code)] // built by parse_pre, consumed by the window
#[derive(Debug, Clone, PartialEq)]
pub struct Pre {
    pub n: u64,
    pub line: String,
}

#[allow(dead_code)] // built by parse_post, consumed by the window
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub n: u64,
    pub exit: i32,
    pub ms: i64,
    pub line: String,
}

#[allow(dead_code)] // returned by kind_of, consumed by the window
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Bash,
    Zsh,
}

#[allow(dead_code)] // returned by prepare, consumed by the window
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub files: Vec<(String, String)>,
}

/// Parse a pre event value: `<n>|<line>`.
#[allow(dead_code)] // called by the window when a pre termprop arrives
pub fn parse_pre(v: &str) -> Option<Pre> {
    let (n_str, line) = v.split_once('|')?;
    let n = n_str.parse::<u64>().ok()?;
    Some(Pre {
        n,
        line: line.to_string(),
    })
}

/// Parse a post event value: `<n>|<exit>|<ms>|<line>`.
#[allow(dead_code)] // called by the window when a post termprop arrives
pub fn parse_post(v: &str) -> Option<Post> {
    let mut parts = v.splitn(4, '|');
    let n_str = parts.next()?;
    let exit_str = parts.next()?;
    let ms_str = parts.next()?;
    let line = parts.next()?;
    let n = n_str.parse::<u64>().ok()?;
    let exit = exit_str.parse::<i32>().ok()?;
    let ms = ms_str.parse::<i64>().ok()?;
    Some(Post {
        n,
        exit,
        ms,
        line: line.to_string(),
    })
}

/// Determine shell kind from the file name.
#[allow(dead_code)] // called by prepare and by the window
pub fn kind_of(shell_path: &str) -> Option<Kind> {
    let name = Path::new(shell_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let base = name.trim_start_matches('-');
    if base == "bash" || base.starts_with("bash-") {
        Some(Kind::Bash)
    } else if base == "zsh" || base.starts_with("zsh-") {
        Some(Kind::Zsh)
    } else {
        None
    }
}

/// Build a plan for shell integration.
/// `argv` is the command the window would start without integration.
/// `dir` is an absolute folder for the script files.
/// `zdotdir` is the user's own ZDOTDIR if set.
#[allow(dead_code)] // called by the window before it spawns a shell
pub fn prepare(argv: &[String], dir: &str, zdotdir: Option<&str>) -> Option<Plan> {
    if argv.is_empty() {
        return None;
    }
    let shell = &argv[0];
    let kind = kind_of(shell)?;
    // Only allow -l, --login, -i as extra arguments.
    for arg in &argv[1..] {
        if arg != "-l" && arg != "--login" && arg != "-i" {
            return None;
        }
    }
    let login = shell.starts_with('-')
        || argv[1..].iter().any(|a| a == "-l" || a == "--login");
    let shell_name = shell.strip_prefix('-').unwrap_or(shell.as_str()).to_string();
    match kind {
        Kind::Bash => {
            let new_argv = vec![shell_name, "--rcfile".to_string(), format!("{}/vaanam.bash", dir)];
            let mut env = Vec::new();
            if login {
                env.push(("VAANAM_LOGIN".to_string(), "1".to_string()));
            }
            let files = vec![(format!("{}/vaanam.bash", dir), BASH_SCRIPT.to_string())];
            Some(Plan {
                argv: new_argv,
                env,
                files,
            })
        }
        Kind::Zsh => {
            let mut env = vec![("ZDOTDIR".to_string(), format!("{}/zsh", dir))];
            if let Some(z) = zdotdir {
                if !z.is_empty() {
                    env.push(("VAANAM_ZDOTDIR".to_string(), z.to_string()));
                }
            }
            let files = vec![
                (format!("{}/zsh/.zshenv", dir), ZSHENV_SCRIPT.to_string()),
                (format!("{}/zsh/vaanam.zsh", dir), ZSH_SCRIPT.to_string()),
            ];
            let mut new_argv = argv.to_vec();
            new_argv[0] = shell_name;
            Some(Plan {
                argv: new_argv,
                env,
                files,
            })
        }
    }
}

/// Write the files of a plan. Creates the folder (mode 700), writes a file only when its text
/// differs (temp file + rename, mode 600). Returns an error text on failure.
#[allow(dead_code)] // called by the window after prepare
pub fn install(plan: &Plan) -> Result<(), String> {
    for (path, text) in &plan.files {
        let p = Path::new(path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create dir {}: {}", parent.display(), e))?;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
        // Check if file exists and has same content.
        if let Ok(existing) = fs::read_to_string(p) {
            if existing == *text {
                continue;
            }
        }
        let tmp = format!("{}.tmp.{}", path, std::process::id());
        {
            let mut f = fs::File::create(&tmp).map_err(|e| format!("create {}: {}", tmp, e))?;
            f.write_all(text.as_bytes()).map_err(|e| format!("write {}: {}", tmp, e))?;
            f.sync_all().map_err(|e| format!("sync {}: {}", tmp, e))?;
        }
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("chmod {}: {}", tmp, e))?;
        fs::rename(&tmp, p).map_err(|e| format!("rename {}: {}", tmp, e))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Bash script (must load without error in bash 3.2)
// ---------------------------------------------------------------------------

#[allow(dead_code)] // written to disk by install
const BASH_SCRIPT: &str = r#"# vaanam bash integration
if [ "${VAANAM_LOGIN:-}" = "1" ]; then
    unset VAANAM_LOGIN
    if [ -r /etc/profile ]; then . /etc/profile; fi
    for _vaanam_f in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
        if [ -r "$_vaanam_f" ]; then . "$_vaanam_f"; break; fi
    done
    unset _vaanam_f
else
    if [ -r "$HOME/.bashrc" ]; then . "$HOME/.bashrc"; fi
fi

if [ "${VAANAM_SHELL_INTEGRATION:-1}" != "0" ] && [ -z "${_vaanam_loaded:-}" ]; then
    _vaanam_loaded=1
    _vaanam_x=x
    _vaanam_n=0
    _vaanam_k=0
    _vaanam_h=
    _vaanam_on=
    _vaanam_t=

    _vaanam_esc() {
        local s=$1
        s=${s:0:700}
        s=${s//\\/\\\\}
        s=${s//;/\\s}
        s=${s//$'\n'/\\n}
        s=${s//[[:cntrl:]]/ }
        _vaanam_e=$s
    }

    _vaanam_now_ms() {
        if [ -n "${EPOCHREALTIME:-}" ]; then
            _vaanam_now=$(( ${EPOCHREALTIME/[.,]/} / 1000 ))
        else
            _vaanam_now=$(( SECONDS * 1000 ))
        fi
    }

    _vaanam_hist() {
        local h num line
        h=$(HISTTIMEFORMAT= builtin history 1)
        h=${h#"${h%%[![:space:]]*}"}
        num=${h%%[[:space:]]*}
        num=${num%\*}
        line=${h#"$num"}
        line=${line:2}
        if [ "$num" = "${_vaanam_h:-}" ]; then
            line=""
        fi
        case $line in
            " "*) line="" ;;
        esac
        _vaanam_num=$num
        _vaanam_l=$line
    }

    _vaanam_pre() {
        _vaanam_hist
        _vaanam_esc "$_vaanam_l"
        printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.pre" "${_vaanam_n}|${_vaanam_e}"
    }

    _vaanam_post() {
        local e=$?
        _vaanam_hist
        if [ "${_vaanam_on:-}" = "1" ]; then
            local ms=-1
            if [ -n "${_vaanam_t:-}" ]; then
                _vaanam_now_ms
                ms=$(( _vaanam_now - _vaanam_t ))
            fi
            _vaanam_esc "$_vaanam_l"
            printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.post" "${_vaanam_n}|${e}|${ms}|${_vaanam_e}"
            _vaanam_on=
        else
            if [ "${_vaanam_old:-0}" = "1" ]; then
                if [ -z "${_vaanam_h:-}" ]; then
                    _vaanam_h=$_vaanam_num
                elif [ "$_vaanam_num" != "$_vaanam_h" ]; then
                    _vaanam_n=$((_vaanam_n + 1))
                    _vaanam_esc "$_vaanam_l"
                    printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.post" "${_vaanam_n}|${e}|-1|${_vaanam_e}"
                fi
            fi
        fi
        _vaanam_k=$((_vaanam_k + 1))
        printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.prompt" "${_vaanam_k}"
        _vaanam_h=$_vaanam_num
        return $e
    }

    if [ "${_vaanam_force_old:-0}" = "1" ]; then
        _vaanam_old=1
    elif [ "${BASH_VERSINFO[0]}" -gt 4 ] || { [ "${BASH_VERSINFO[0]}" -eq 4 ] && [ "${BASH_VERSINFO[1]}" -ge 4 ]; }; then
        _vaanam_old=0
        if [ -n "${EPOCHREALTIME:-}" ]; then
            _vaanam_now_expr='${EPOCHREALTIME/[.,]/}/1000'
        else
            _vaanam_now_expr='SECONDS*1000'
        fi
        _vaanam_ps0='${_vaanam_x:$((_vaanam_on=1,_vaanam_t='"$_vaanam_now_expr"',_vaanam_n+=1,0)):0}$(_vaanam_pre)'
        PS0="${_vaanam_ps0}${PS0-}"
    else
        _vaanam_old=1
    fi

    _vaanam_pc=$(declare -p PROMPT_COMMAND 2>/dev/null)
    case $_vaanam_pc in
        "declare -a"*) PROMPT_COMMAND=(_vaanam_post "${PROMPT_COMMAND[@]}") ;;
        *) PROMPT_COMMAND="_vaanam_post${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
    esac
    unset _vaanam_pc
fi
"#;

// ---------------------------------------------------------------------------
// Zsh scripts
// ---------------------------------------------------------------------------

#[allow(dead_code)] // written to disk by install
const ZSHENV_SCRIPT: &str = r#"_vaanam_dir="${ZDOTDIR}"
if [[ -n "${VAANAM_ZDOTDIR+x}" ]]; then
    builtin export ZDOTDIR="$VAANAM_ZDOTDIR"
    builtin unset VAANAM_ZDOTDIR
else
    builtin unset ZDOTDIR
fi
if [[ -r "${ZDOTDIR:-$HOME}/.zshenv" ]]; then
    source "${ZDOTDIR:-$HOME}/.zshenv"
fi
if [[ -o interactive ]] && [[ "${VAANAM_SHELL_INTEGRATION:-1}" != "0" ]]; then
    source "$_vaanam_dir/vaanam.zsh"
fi
builtin unset _vaanam_dir
"#;

#[allow(dead_code)] // written to disk by install
const ZSH_SCRIPT: &str = r#"# vaanam zsh integration
if [[ -n "${_vaanam_loaded:-}" ]]; then
    return 0
fi
_vaanam_loaded=1
zmodload -F zsh/datetime p:EPOCHREALTIME 2>/dev/null

typeset -gi _vaanam_n=0 _vaanam_k=0
typeset -g _vaanam_on= _vaanam_t= _vaanam_line=

_vaanam_esc() {
    emulate -L zsh
    local s=$1
    s=${s[1,700]}
    s=${s//\\/\\\\}
    s=${s//;/\\s}
    s=${s//$'\n'/\\n}
    s=${s//[[:cntrl:]]/ }
    _vaanam_e=$s
}

_vaanam_preexec() {
    emulate -L zsh
    local line=$1
    _vaanam_n=$(( _vaanam_n + 1 ))
    _vaanam_t=$EPOCHREALTIME
    if [[ $line == ' '* ]]; then
        line=""
    fi
    _vaanam_line=$line
    _vaanam_esc "$line"
    printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.pre" "${_vaanam_n}|${_vaanam_e}"
    _vaanam_on=1
}

_vaanam_precmd() {
    local e=$?
    emulate -L zsh
    if [[ -n $_vaanam_on ]]; then
        local ms=-1
        if [[ -n $_vaanam_t ]]; then
            local diff=$(( EPOCHREALTIME - _vaanam_t ))
            printf -v ms '%.0f' $(( diff * 1000 ))
        fi
        _vaanam_esc "$_vaanam_line"
        printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.post" "${_vaanam_n}|${e}|${ms}|${_vaanam_e}"
        _vaanam_on=
    fi
    _vaanam_k=$(( _vaanam_k + 1 ))
    printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.prompt" "${_vaanam_k}"
    return $e
}

typeset -ga precmd_functions preexec_functions
precmd_functions=(_vaanam_precmd ${precmd_functions})
preexec_functions=(${preexec_functions} _vaanam_preexec)
"#;

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    #[test]
    fn parse_pre_good() {
        let p = parse_pre("1|echo hello").unwrap();
        assert_eq!(p.n, 1);
        assert_eq!(p.line, "echo hello");
    }

    #[test]
    fn parse_pre_empty_line() {
        let p = parse_pre("2|").unwrap();
        assert_eq!(p.n, 2);
        assert_eq!(p.line, "");
    }

    #[test]
    fn parse_pre_pipe_in_line() {
        let p = parse_pre("3|echo a|b").unwrap();
        assert_eq!(p.n, 3);
        assert_eq!(p.line, "echo a|b");
    }

    #[test]
    fn parse_pre_bad_number() {
        assert!(parse_pre("x|echo").is_none());
        assert!(parse_pre("").is_none());
        assert!(parse_pre("1").is_none());
    }

    #[test]
    fn parse_post_good() {
        let p = parse_post("4|0|123|ls -l").unwrap();
        assert_eq!(p.n, 4);
        assert_eq!(p.exit, 0);
        assert_eq!(p.ms, 123);
        assert_eq!(p.line, "ls -l");
    }

    #[test]
    fn parse_post_too_few_fields() {
        assert!(parse_post("4|0|123").is_none());
        assert!(parse_post("4|0").is_none());
        assert!(parse_post("").is_none());
    }

    #[test]
    fn parse_post_bad_numbers() {
        assert!(parse_post("x|0|123|ls").is_none());
        assert!(parse_post("4|x|123|ls").is_none());
        assert!(parse_post("4|0|x|ls").is_none());
    }

    #[test]
    fn kind_of_bash_zsh() {
        assert_eq!(kind_of("/bin/bash"), Some(Kind::Bash));
        assert_eq!(kind_of("/bin/zsh"), Some(Kind::Zsh));
        assert_eq!(kind_of("-bash"), Some(Kind::Bash));
        assert_eq!(kind_of("-zsh"), Some(Kind::Zsh));
        assert_eq!(kind_of("bash-5.2"), Some(Kind::Bash));
        assert_eq!(kind_of("/bin/sh"), None);
    }

    #[test]
    fn prepare_bash_login() {
        let argv = vec!["/bin/bash".to_string(), "-l".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None).unwrap();
        assert_eq!(plan.argv[0], "/bin/bash");
        assert_eq!(plan.argv[1], "--rcfile");
        assert!(plan.argv[2].ends_with("/vaanam.bash"));
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_LOGIN" && v == "1"));
        assert_eq!(plan.files.len(), 1);
    }

    #[test]
    fn prepare_bash_dash_argv0_is_login() {
        let argv = vec!["-bash".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None).unwrap();
        assert_eq!(plan.argv[0], "bash");
        assert_eq!(plan.argv[1], "--rcfile");
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_LOGIN" && v == "1"));
    }

    #[test]
    fn prepare_zsh_dash_argv0_is_login() {
        let argv = vec!["-zsh".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None).unwrap();
        assert_eq!(plan.argv[0], "zsh");
        assert!(plan.env.iter().any(|(k, v)| k == "ZDOTDIR"));
    }

    #[test]
    fn prepare_bash_extra_arg_none() {
        let argv = vec!["/bin/bash".to_string(), "-c".to_string(), "echo".to_string()];
        assert!(prepare(&argv, "/tmp/vaanam", None).is_none());
    }

    #[test]
    fn prepare_zsh_with_zdotdir() {
        let argv = vec!["/bin/zsh".to_string(), "-l".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", Some("/home/user/.config/zsh")).unwrap();
        assert_eq!(plan.argv, argv);
        assert!(plan.env.iter().any(|(k, v)| k == "ZDOTDIR" && v == "/tmp/vaanam/zsh"));
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_ZDOTDIR" && v == "/home/user/.config/zsh"));
        assert_eq!(plan.files.len(), 2);
    }

    #[test]
    fn prepare_dir_with_space() {
        let argv = vec!["/bin/bash".to_string()];
        let plan = prepare(&argv, "/tmp/Application Support/vaanam", None).unwrap();
        assert!(plan.argv[2].contains("Application Support"));
    }

    #[test]
    fn install_creates_and_does_not_rewrite() {
        let dir = std::env::temp_dir().join(format!("vaanam_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let argv = vec!["/bin/bash".to_string()];
        let plan = prepare(&argv, dir.to_str().unwrap(), None).unwrap();
        install(&plan).unwrap();
        let path = &plan.files[0].0;
        let meta = fs::metadata(path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        let mtime1 = meta.modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        install(&plan).unwrap();
        let mtime2 = fs::metadata(path).unwrap().modified().unwrap();
        assert_eq!(mtime1, mtime2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bash_syntax_check() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_syntax_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let script = dir.join("vaanam.bash");
        fs::write(&script, BASH_SCRIPT).unwrap();
        let out = Command::new("/bin/bash")
            .arg("-n")
            .arg(&script)
            .output()
            .unwrap();
        assert!(out.status.success(), "bash -n failed: {}", String::from_utf8_lossy(&out.stderr));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_integration() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_real_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        // .bashrc sets PROMPT_COMMAND and PS1
        fs::write(
            home.join(".bashrc"),
            "PROMPT_COMMAND='true'\nPS1='P> '\nHISTCONTROL=ignorespace\nPS0=$'\\033]666;x!\\033\\\\'\n",
        )
        .unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"echo one\n secret-cmd\nfalse\nexit\n").unwrap();
        }
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        // Post events: echo one, empty (private command), false.
        assert!(stdout.contains("vte.ext.vaanam.post=1|0|"), "missing echo one post: {}", stdout);
        assert!(stdout.contains("|echo one"), "missing echo one line: {}", stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=2|127|"), "missing private post: {}", stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=3|1|"), "missing false post: {}", stdout);
        assert!(stdout.contains("|false"), "missing false line: {}", stdout);
        // The private command must not appear in any event.
        assert!(!stdout.contains("secret-cmd"), "private command leaked: {}", stdout);
        // Our PS0 text must not be escaped by another tool's trailing backslash.
        assert!(!stdout.contains("_vaanam_x"), "PS0 text leaked: {}", stdout);
        // Exactly 3 post events before exit.
        let post_count = stdout.matches("vte.ext.vaanam.post=").count();
        assert_eq!(post_count, 3, "expected 3 post events, got {}: {}", post_count, stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_old_path_first_prompt_no_post() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_old_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        fs::write(home.join(".bashrc"), "PS1='P> '\n").unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "old command\n").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("_vaanam_force_old", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"echo one\nexit\n").unwrap();
        }
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.contains("|old command"), "old history leaked: {}", stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=1|0|"), "missing echo one post: {}", stdout);
        assert!(stdout.contains("|echo one"), "missing echo one line: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zsh_precmd_saves_status_first() {
        let marker = "_vaanam_precmd() {\n";
        let start = ZSH_SCRIPT.find(marker).expect("precmd not found");
        let rest = &ZSH_SCRIPT[start + marker.len()..];
        let first = rest.lines().next().unwrap_or("");
        assert_eq!(first.trim(), "local e=$?", "first line was {:?}", first);
    }
}
