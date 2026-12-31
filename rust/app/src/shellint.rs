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
/// Termprop that tells the window that VTE worked through the bytes before a picture.
pub const PROP_WAIT: &str = "vte.ext.vaanam.wait";
/// Termprop that marks the end of a large piece of output: VTE worked through
/// everything before it. A property of its own, so that a waiting picture is
/// not forgotten when two markers fall in one piece.
pub const PROP_FED: &str = "vte.ext.vaanam.fed";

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
    Fish,
}

#[allow(dead_code)] // returned by parse_far, consumed by the window
#[derive(Debug, Clone, PartialEq)]
pub enum FarEv {
    Pre { tag: u32, n: u64, line: String },
    Post { tag: u32, n: u64, exit: i32, ms: i64, line: String },
    Prompt { tag: u32, host: String, folder: String },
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
    } else if base == "fish" || base.starts_with("fish-") {
        Some(Kind::Fish)
    } else {
        None
    }
}

fn is_invisible(c: char) -> bool {
    let u = c as u32;
    (0x200B..=0x200F).contains(&u)
        || (0x2028..=0x202E).contains(&u)
        || (0x2060..=0x2069).contains(&u)
        || u == 0xFEFF
}

/// Clean untrusted text from a far shell: control characters become one space,
/// invisible characters are dropped, then cut at `max` chars.
#[allow(dead_code)] // called by parse_far
pub fn far_text(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for c in s.chars() {
        if count >= max {
            break;
        }
        if c.is_control() {
            out.push(' ');
            count += 1;
        } else if is_invisible(c) {
            continue;
        } else {
            out.push(c);
            count += 1;
        }
    }
    out
}

fn parse_far_n(s: &str) -> Option<u64> {
    let n = s.parse::<u64>().ok()?;
    if n == 0 || n > 4_000_000_000 {
        return None;
    }
    Some(n)
}

/// Parse a far event value: `~TAG:...`. `name` is one of PROP_PRE, PROP_POST, PROP_PROMPT.
#[allow(dead_code)] // called by the window when a far termprop arrives
pub fn parse_far(name: &str, value: &str) -> Option<FarEv> {
    let rest = value.strip_prefix('~')?;
    let (tag_str, body) = rest.split_once(':')?;
    if tag_str.is_empty() || tag_str.len() > 9 || !tag_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let tag: u32 = tag_str.parse().ok()?;
    match name {
        PROP_PRE => {
            let (n_str, line) = body.split_once('|')?;
            let n = parse_far_n(n_str)?;
            Some(FarEv::Pre {
                tag,
                n,
                line: far_text(line, 700),
            })
        }
        PROP_POST => {
            let mut parts = body.splitn(4, '|');
            let n_str = parts.next()?;
            let exit_str = parts.next()?;
            let ms_str = parts.next()?;
            let line = parts.next()?;
            let n = parse_far_n(n_str)?;
            let exit_raw = exit_str.parse::<i32>().ok()?;
            let exit = exit_raw.clamp(0, 255);
            let ms_raw = ms_str.parse::<i64>().ok()?;
            let ms = if ms_raw < -1 || ms_raw > 31 * 86_400_000 {
                -1
            } else {
                ms_raw
            };
            Some(FarEv::Post {
                tag,
                n,
                exit,
                ms,
                line: far_text(line, 700),
            })
        }
        PROP_PROMPT => {
            let mut parts = body.splitn(3, '|');
            let k_str = parts.next()?;
            let host = parts.next()?;
            let folder = parts.next()?;
            let _k = parse_far_n(k_str)?;
            Some(FarEv::Prompt {
                tag,
                host: far_text(host, 1100),
                folder: far_text(folder, 1100),
            })
        }
        _ => None,
    }
}

fn escape_fish_single(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c == '\'' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Build a plan for shell integration.
/// `argv` is the command the window would start without integration.
/// `dir` is an absolute folder for the script files.
/// `zdotdir` is the user's own ZDOTDIR if set.
/// `prompt` is the configured prompt mode ("own" or "vaanam").
#[allow(dead_code)] // called by the window before it spawns a shell
pub fn prepare(argv: &[String], dir: &str, zdotdir: Option<&str>, prompt: &str) -> Option<Plan> {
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
    let prompt_mode = if prompt == "vaanam" { "vaanam" } else { "own" };
    match kind {
        Kind::Bash => {
            let new_argv = vec![shell_name, "--rcfile".to_string(), format!("{}/vaanam.bash", dir)];
            let mut env = Vec::new();
            if login {
                env.push(("VAANAM_LOGIN".to_string(), "1".to_string()));
            }
            if prompt_mode == "vaanam" {
                env.push(("VAANAM_PROMPT".to_string(), "vaanam".to_string()));
            }
            let files = vec![(format!("{}/vaanam.bash", dir), BASH_SCRIPT.to_string())];
            Some(Plan {
                argv: new_argv,
                env,
                files,
            })
        }
        Kind::Fish => {
            let mut new_argv = vec![shell_name];
            if login {
                new_argv.push("-l".to_string());
            }
            let script_path = format!("{}/vaanam.fish", dir);
            let escaped = escape_fish_single(&script_path);
            new_argv.push("--init-command".to_string());
            new_argv.push(format!("source '{}'", escaped));
            let files = vec![(script_path, FISH_SCRIPT.to_string())];
            Some(Plan {
                argv: new_argv,
                env: Vec::new(),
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
            if prompt_mode == "vaanam" {
                env.push(("VAANAM_PROMPT".to_string(), "vaanam".to_string()));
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
    # Readline reads ~/.inputrc now, so that vi mode is known at the first prompt.
    bind -q abort > /dev/null 2>&1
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
        if [ "${VAANAM_PROMPT:-}" = "vaanam" ]; then
            _vaanam_update_prompt "$e"
        fi
        _vaanam_k=$((_vaanam_k + 1))
        local vi=
        [[ -o vi ]] && vi='|vi'
        printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.prompt" "${_vaanam_k}${vi}"
        _vaanam_h=${_vaanam_num:-0}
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
        # Exported by some .bashrc files: a nested bash has the variable but not the function.
        *) PROMPT_COMMAND='${_vaanam_loaded:+_vaanam_post}'"${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
    esac
    unset _vaanam_pc

    if [ "${VAANAM_PROMPT:-}" = "vaanam" ]; then
        VIRTUAL_ENV_DISABLE_PROMPT=1
        _vaanam_folder=
        _vaanam_branch=
        _vaanam_dirty=
        _vaanam_sign=
        _vaanam_host=
        _vaanam_venv=
        _vaanam_git_slow=0

        _vaanam_esc_prompt() {
            local s=$1
            _vaanam_ep=$s
        }

        _vaanam_update_prompt() {
            local e=$1
            _vaanam_venv=
            if [ -n "${VIRTUAL_ENV:-}" ]; then
                local v=${VIRTUAL_ENV##*/}
                _vaanam_esc_prompt "$v"
                _vaanam_venv="(${_vaanam_ep}) "
            fi
            _vaanam_host=
            if [ -n "${SSH_CONNECTION:-}" ]; then
                _vaanam_host="${USER:-$(id -un)}@${HOSTNAME:-$(hostname)} "
            fi
            local p=$PWD
            if [ "$p" = "$HOME" ]; then
                p="~"
            else
                case $p in
                    "$HOME"/*) p="~/${p#"$HOME"/}" ;;
                esac
            fi
            local IFS=/
            local -a parts
            read -r -a parts <<< "$p"
            local n=${#parts[@]}
            local start=0
            if [ "$n" -gt 3 ]; then
                start=$((n - 3))
            fi
            local out=
            local i=$start
            while [ "$i" -lt "$n" ]; do
                if [ -z "$out" ]; then
                    out=${parts[$i]}
                else
                    out="$out/${parts[$i]}"
                fi
                i=$((i + 1))
            done
            if [ "$start" -gt 0 ]; then
                out=".../$out"
            fi
            _vaanam_esc_prompt "$out"
            _vaanam_folder=$_vaanam_ep

            _vaanam_branch=
            _vaanam_dirty=
            local d=$PWD
            local gitdir=
            while [ -n "$d" ]; do
                if [ -e "$d/.git" ]; then
                    if [ -d "$d/.git" ]; then
                        gitdir="$d/.git"
                    else
                        local line=
                        read -r line < "$d/.git" 2>/dev/null
                        case $line in
                            "gitdir: "*) gitdir="${line#gitdir: }" ;;
                        esac
                        case $gitdir in
                            /*) ;;
                            *) gitdir="$d/$gitdir" ;;
                        esac
                    fi
                    break
                fi
                [ "$d" = "/" ] && break
                d=${d%/*}
                [ -z "$d" ] && d="/"
            done
            if [ -n "$gitdir" ] && [ -r "$gitdir/HEAD" ]; then
                local head=
                read -r head < "$gitdir/HEAD" 2>/dev/null
                case $head in
                    "ref: refs/heads/"*) _vaanam_branch=${head#ref: refs/heads/} ;;
                    *) _vaanam_branch= ;;
                esac
                if [ -n "$_vaanam_branch" ]; then
                    _vaanam_esc_prompt "$_vaanam_branch"
                    _vaanam_branch=" $_vaanam_ep"
                    if [ "${_vaanam_git_slow:-0}" != "1" ]; then
                        local t0 t1 ms rc
                        if [ -n "${EPOCHREALTIME:-}" ]; then
                            t0=${EPOCHREALTIME/[.,]/}
                            GIT_OPTIONAL_LOCKS=0 git diff --quiet --ignore-submodules HEAD 2>/dev/null
                            rc=$?
                            t1=${EPOCHREALTIME/[.,]/}
                            ms=$(( (t1 - t0) / 1000 ))
                        else
                            t0=$(date +%s%N 2>/dev/null)
                            GIT_OPTIONAL_LOCKS=0 git diff --quiet --ignore-submodules HEAD 2>/dev/null
                            rc=$?
                            t1=$(date +%s%N 2>/dev/null)
                            if [ -n "$t0" ] && [ -n "$t1" ]; then
                                ms=$(( (t1 - t0) / 1000000 ))
                            else
                                ms=0
                            fi
                        fi
                        if [ "$ms" -gt 80 ]; then
                            _vaanam_git_slow=1
                        fi
                        if [ "$rc" -eq 1 ]; then
                            _vaanam_dirty='*'
                        fi
                    fi
                fi
            fi
            if [ "$(id -u)" = "0" ]; then
                _vaanam_sign='#'
            else
                _vaanam_sign='❯'
            fi
            # A colour code inside a variable would be printed as text: two fixed places, one filled.
            _vaanam_ok=
            _vaanam_bad=
            if [ "$e" -eq 0 ] && [ "$_vaanam_sign" != '#' ]; then _vaanam_ok=" $_vaanam_sign"; else _vaanam_bad=" $_vaanam_sign"; fi
        }

        _vaanam_ps1=''
        _vaanam_ps1="${_vaanam_ps1}\[\033[38;5;8m\]\${_vaanam_venv}\[\033[0m\]"
        _vaanam_ps1="${_vaanam_ps1}\[\033[38;5;11m\]\${_vaanam_host}\[\033[0m\]"
        _vaanam_ps1="${_vaanam_ps1}\[\033[1;38;5;12m\]\${_vaanam_folder}\[\033[0m\]"
        _vaanam_ps1="${_vaanam_ps1}\[\033[38;5;13m\]\${_vaanam_branch}\[\033[0m\]"
        _vaanam_ps1="${_vaanam_ps1}\[\033[38;5;11m\]\${_vaanam_dirty}\[\033[0m\]"
        _vaanam_ps1="${_vaanam_ps1}\[\033[38;5;10m\]\${_vaanam_ok}\[\033[38;5;9m\]\${_vaanam_bad}\[\033[0m\] "
        PS1="$_vaanam_ps1"
    fi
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
    if [[ "${VAANAM_PROMPT:-}" == "vaanam" ]]; then
        _vaanam_update_prompt "$e"
    fi
    _vaanam_k=$(( _vaanam_k + 1 ))
    local vi=
    [[ "$(bindkey -lL main 2>/dev/null)" == *viins* ]] && vi='|vi'
    printf '\033]666;%s=%s\033\\' "vte.ext.vaanam.prompt" "${_vaanam_k}${vi}"
    return $e
}

typeset -ga precmd_functions preexec_functions
precmd_functions=(_vaanam_precmd ${precmd_functions})
preexec_functions=(${preexec_functions} _vaanam_preexec)

if [[ "${VAANAM_PROMPT:-}" == "vaanam" ]]; then
    VIRTUAL_ENV_DISABLE_PROMPT=1
    typeset -g _vaanam_folder= _vaanam_branch= _vaanam_dirty= _vaanam_sign= _vaanam_host= _vaanam_venv=
    typeset -gi _vaanam_git_slow=0

    _vaanam_esc_prompt() {
        emulate -L zsh
        local s=$1
        s=${s//\\/\\\\}
        s=${s//\%/%%}
        _vaanam_ep=$s
    }

    _vaanam_update_prompt() {
        local e=$1
        _vaanam_venv=
        if [[ -n "${VIRTUAL_ENV:-}" ]]; then
            local v=${VIRTUAL_ENV##*/}
            _vaanam_esc_prompt "$v"
            _vaanam_venv="(${_vaanam_ep}) "
        fi
        _vaanam_host=
        if [[ -n "${SSH_CONNECTION:-}" ]]; then
            _vaanam_host="${USER:-$(id -un)}@${HOSTNAME:-$(hostname)} "
        fi
        local p=$PWD
        if [[ "$p" == "$HOME" ]]; then
            p="~"
        elif [[ "$p" == "$HOME"/* ]]; then
            p="~/${p#"$HOME"/}"
        fi
        local -a parts
        parts=(${(s:/:)p})
        local n=${#parts[@]}
        local start=0
        if (( n > 3 )); then
            start=$((n - 3))
        fi
        local out=
        local i=$start
        while (( i < n )); do
            if [[ -z "$out" ]]; then
                out=${parts[$i]}
            else
                out="$out/${parts[$i]}"
            fi
            i=$((i + 1))
        done
        if (( start > 0 )); then
            out=".../$out"
        fi
        _vaanam_esc_prompt "$out"
        _vaanam_folder=$_vaanam_ep

        _vaanam_branch=
        _vaanam_dirty=
        local d=$PWD
        local gitdir=
        while [[ -n "$d" ]]; do
            if [[ -e "$d/.git" ]]; then
                if [[ -d "$d/.git" ]]; then
                    gitdir="$d/.git"
                else
                    local line=
                    read -r line < "$d/.git" 2>/dev/null
                    if [[ "$line" == "gitdir: "* ]]; then
                        gitdir="${line#gitdir: }"
                    fi
                    if [[ "$gitdir" != /* ]]; then
                        gitdir="$d/$gitdir"
                    fi
                fi
                break
            fi
            [[ "$d" == "/" ]] && break
            d=${d%/*}
            [[ -z "$d" ]] && d="/"
        done
        if [[ -n "$gitdir" && -r "$gitdir/HEAD" ]]; then
            local head=
            read -r head < "$gitdir/HEAD" 2>/dev/null
            if [[ "$head" == "ref: refs/heads/"* ]]; then
                _vaanam_branch=${head#ref: refs/heads/}
            else
                _vaanam_branch=
            fi
            if [[ -n "$_vaanam_branch" ]]; then
                _vaanam_esc_prompt "$_vaanam_branch"
                _vaanam_branch=$_vaanam_ep
                if (( _vaanam_git_slow == 0 )); then
                    local t0 t1 ms rc
                    if [[ -n "${EPOCHREALTIME:-}" ]]; then
                        t0=${EPOCHREALTIME/[.,]/}
                        GIT_OPTIONAL_LOCKS=0 git diff --quiet --ignore-submodules HEAD 2>/dev/null
                        rc=$?
                        t1=${EPOCHREALTIME/[.,]/}
                        ms=$(( (t1 - t0) / 1000 ))
                    else
                        t0=$(date +%s%N 2>/dev/null)
                        GIT_OPTIONAL_LOCKS=0 git diff --quiet --ignore-submodules HEAD 2>/dev/null
                        rc=$?
                        t1=$(date +%s%N 2>/dev/null)
                        if [[ -n "$t0" && -n "$t1" ]]; then
                            ms=$(( (t1 - t0) / 1000000 ))
                        else
                            ms=0
                        fi
                    fi
                    if (( ms > 80 )); then
                        _vaanam_git_slow=1
                    fi
                    if (( rc == 1 )); then
                        _vaanam_dirty='*'
                    fi
                fi
            fi
        fi
        if [[ "$(id -u)" == "0" ]]; then
            _vaanam_sign='#'
            _vaanam_sign_color='%F{9}'
        else
            _vaanam_sign='❯'
            if (( e == 0 )); then
                _vaanam_sign_color='%F{10}'
            else
                _vaanam_sign_color='%F{9}'
            fi
        fi
    }

    _vaanam_ps1=''
    _vaanam_ps1="${_vaanam_ps1}%F{8}\${_vaanam_venv}%f"
    _vaanam_ps1="${_vaanam_ps1}%F{11}\${_vaanam_host}%f"
    _vaanam_ps1="${_vaanam_ps1}%B%F{12}\${_vaanam_folder}%f%b"
    _vaanam_ps1="${_vaanam_ps1}%F{13}\${_vaanam_branch}%f"
    _vaanam_ps1="${_vaanam_ps1}%F{11}\${_vaanam_dirty}%f"
    _vaanam_ps1="${_vaanam_ps1}\${_vaanam_sign_color}\${_vaanam_sign}%f "
    PROMPT="$_vaanam_ps1"
fi
"#;

// ---------------------------------------------------------------------------
// Fish script
// ---------------------------------------------------------------------------

#[allow(dead_code)] // written to disk by install
const FISH_SCRIPT: &str = r#"# vaanam fish integration
if test "$VAANAM_SHELL_INTEGRATION" = "0"
    return
end
if not status is-interactive
    return
end
if set -q _vaanam_loaded
    return
end
set -g _vaanam_loaded 1

set -g _vaanam_n 0
set -g _vaanam_k 0
set -g _vaanam_e ""

function _vaanam_esc
    set -l s $argv[1]
    set s (string sub -l 700 -- "$s")
    set s (string replace -a -- '\\' '\\\\' "$s")
    set s (string replace -a -- ';' '\\s' "$s")
    set s (string replace -a -- \n '\\n' "$s")
    set s (string replace -ra -- '[[:cntrl:]]' ' ' "$s")
    set -g _vaanam_e $s
end

function _vaanam_pre --on-event fish_preexec
    set -l line $argv[1]
    set -g _vaanam_n (math $_vaanam_n + 1)
    if string match -q ' *' -- "$line"
        set line ""
    end
    if set -q fish_private_mode
        set line ""
    end
    _vaanam_esc "$line"
    printf '\033]666;%s=%s\033\134' "vte.ext.vaanam.pre" "$_vaanam_n|$_vaanam_e"
end

function _vaanam_post --on-event fish_postexec
    set -l e $status
    set -l line $argv[1]
    if string match -q ' *' -- "$line"
        set line ""
    end
    if set -q fish_private_mode
        set line ""
    end
    set -l ms $CMD_DURATION
    if test -z "$ms"
        set ms -1
    end
    _vaanam_esc "$line"
    printf '\033]666;%s=%s\033\134' "vte.ext.vaanam.post" "$_vaanam_n|$e|$ms|$_vaanam_e"
end

function _vaanam_prompt --on-event fish_prompt
    set -g _vaanam_k (math $_vaanam_k + 1)
    set -l vi ""
    if test "$fish_key_bindings" = "fish_vi_key_bindings"
        set vi "|vi"
    end
    printf '\033]666;%s=%s\033\134' "vte.ext.vaanam.prompt" "$_vaanam_k$vi"
end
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
    fn kind_of_fish() {
        assert_eq!(kind_of("/usr/bin/fish"), Some(Kind::Fish));
        assert_eq!(kind_of("fish-3.6"), Some(Kind::Fish));
        assert_eq!(kind_of("/usr/bin/nu"), None);
    }

    #[test]
    fn prepare_fish() {
        let argv = vec!["/usr/bin/fish".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert_eq!(plan.argv[0], "/usr/bin/fish");
        assert_eq!(plan.argv[1], "--init-command");
        assert!(plan.argv[2].contains("vaanam.fish"));
        assert!(plan.env.is_empty());
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].0, "/tmp/vaanam/vaanam.fish");
    }

    #[test]
    fn prepare_fish_login() {
        let argv = vec!["fish".to_string(), "-l".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert_eq!(plan.argv[0], "fish");
        assert_eq!(plan.argv[1], "-l");
        assert_eq!(plan.argv[2], "--init-command");
    }

    #[test]
    fn prepare_fish_quote_in_dir() {
        let argv = vec!["/usr/bin/fish".to_string()];
        let plan = prepare(&argv, "/tmp/it's", None, "own").unwrap();
        assert!(plan.argv[2].contains("it\\'s"));
    }

    #[test]
    fn fish_script_props_and_no_tab() {
        assert!(FISH_SCRIPT.contains("vte.ext.vaanam.pre"));
        assert!(FISH_SCRIPT.contains("vte.ext.vaanam.post"));
        assert!(FISH_SCRIPT.contains("vte.ext.vaanam.prompt"));
        assert!(!FISH_SCRIPT.contains('\t'));
    }

    #[test]
    fn parse_far_good() {
        let e = parse_far(PROP_PRE, "~7:1|echo hi").unwrap();
        assert_eq!(e, FarEv::Pre { tag: 7, n: 1, line: "echo hi".to_string() });
        let e = parse_far(PROP_POST, "~7:2|0|123|ls -l").unwrap();
        assert_eq!(e, FarEv::Post { tag: 7, n: 2, exit: 0, ms: 123, line: "ls -l".to_string() });
        let e = parse_far(PROP_PROMPT, "~7:3|host|/tmp").unwrap();
        assert_eq!(e, FarEv::Prompt { tag: 7, host: "host".to_string(), folder: "/tmp".to_string() });
    }

    #[test]
    fn parse_far_pipe_in_line() {
        let e = parse_far(PROP_PRE, "~7:1|echo a|b").unwrap();
        assert_eq!(e, FarEv::Pre { tag: 7, n: 1, line: "echo a|b".to_string() });
        let e = parse_far(PROP_POST, "~7:2|0|5|echo a|b").unwrap();
        assert_eq!(e, FarEv::Post { tag: 7, n: 2, exit: 0, ms: 5, line: "echo a|b".to_string() });
    }

    #[test]
    fn parse_far_control_chars() {
        let e = parse_far(PROP_PRE, "~7:1|a\u{1b}b\u{202e}c").unwrap();
        assert_eq!(e, FarEv::Pre { tag: 7, n: 1, line: "a bc".to_string() });
    }

    #[test]
    fn parse_far_long_line() {
        let line = "x".repeat(10000);
        let v = format!("~7:1|{}", line);
        let e = parse_far(PROP_PRE, &v).unwrap();
        if let FarEv::Pre { line, .. } = e {
            assert_eq!(line.chars().count(), 700);
        } else {
            panic!("wrong variant");
        }
    }

    #[test]
    fn parse_far_bad() {
        assert!(parse_far(PROP_PRE, "~:1|a").is_none());
        assert!(parse_far(PROP_PRE, "~x:1|a").is_none());
        assert!(parse_far(PROP_PRE, "~1234567890:1|a").is_none());
        assert!(parse_far(PROP_PRE, "7:1|a").is_none());
        assert!(parse_far(PROP_PRE, "~7:0|a").is_none());
        let e = parse_far(PROP_POST, "~7:1|999|5|a").unwrap();
        assert_eq!(e, FarEv::Post { tag: 7, n: 1, exit: 255, ms: 5, line: "a".to_string() });
        let e = parse_far(PROP_POST, "~7:1|0|-5|a").unwrap();
        assert_eq!(e, FarEv::Post { tag: 7, n: 1, exit: 0, ms: -1, line: "a".to_string() });
    }

    #[test]
    fn local_parsers_reject_far() {
        assert!(parse_pre("~7:1|a").is_none());
        assert!(parse_post("~7:1|0|5|a").is_none());
    }

    #[test]
    fn prepare_bash_login() {
        let argv = vec!["/bin/bash".to_string(), "-l".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert_eq!(plan.argv[0], "/bin/bash");
        assert_eq!(plan.argv[1], "--rcfile");
        assert!(plan.argv[2].ends_with("/vaanam.bash"));
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_LOGIN" && v == "1"));
        assert_eq!(plan.files.len(), 1);
    }

    #[test]
    fn prepare_bash_dash_argv0_is_login() {
        let argv = vec!["-bash".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert_eq!(plan.argv[0], "bash");
        assert_eq!(plan.argv[1], "--rcfile");
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_LOGIN" && v == "1"));
    }

    #[test]
    fn prepare_zsh_dash_argv0_is_login() {
        let argv = vec!["-zsh".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert_eq!(plan.argv[0], "zsh");
        assert!(plan.env.iter().any(|(k, _)| k == "ZDOTDIR"));
    }

    #[test]
    fn prepare_bash_extra_arg_none() {
        let argv = vec!["/bin/bash".to_string(), "-c".to_string(), "echo".to_string()];
        assert!(prepare(&argv, "/tmp/vaanam", None, "own").is_none());
    }

    #[test]
    fn prepare_zsh_with_zdotdir() {
        let argv = vec!["/bin/zsh".to_string(), "-l".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", Some("/home/user/.config/zsh"), "own").unwrap();
        assert_eq!(plan.argv, argv);
        assert!(plan.env.iter().any(|(k, v)| k == "ZDOTDIR" && v == "/tmp/vaanam/zsh"));
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_ZDOTDIR" && v == "/home/user/.config/zsh"));
        assert_eq!(plan.files.len(), 2);
    }

    #[test]
    fn prepare_dir_with_space() {
        let argv = vec!["/bin/bash".to_string()];
        let plan = prepare(&argv, "/tmp/Application Support/vaanam", None, "own").unwrap();
        assert!(plan.argv[2].contains("Application Support"));
    }

    #[test]
    fn prepare_prompt_vaanam_sets_env() {
        let argv = vec!["/bin/bash".to_string()];
        let plan = prepare(&argv, "/tmp/vaanam", None, "vaanam").unwrap();
        assert!(plan.env.iter().any(|(k, v)| k == "VAANAM_PROMPT" && v == "vaanam"));
        let plan2 = prepare(&argv, "/tmp/vaanam", None, "own").unwrap();
        assert!(!plan2.env.iter().any(|(k, _)| k == "VAANAM_PROMPT"));
    }

    #[test]
    fn install_creates_and_does_not_rewrite() {
        let dir = std::env::temp_dir().join(format!("vaanam_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let argv = vec!["/bin/bash".to_string()];
        let plan = prepare(&argv, dir.to_str().unwrap(), None, "own").unwrap();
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
            .env("TERM", "xterm-256color")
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
            .env("TERM", "xterm-256color")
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

    #[test]
    fn real_bash_prompt_vaanam() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_prompt_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let proj = home.join("proj");
        fs::create_dir_all(&proj).unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        fs::write(home.join(".bashrc"), "PS1='P> '\n").unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("TERM", "xterm-256color")
            .env("VAANAM_PROMPT", "vaanam")
            .current_dir(&proj)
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
        // Without a terminal bash writes the prompt to stderr.
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("~/proj"), "prompt folder missing: {}", stderr);
        assert!(stdout.contains("vte.ext.vaanam.post=1|0|"), "missing post: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_prompt_branch_safe() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_branch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let repo = home.join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/a$(touch pwned)b\n").unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        fs::write(home.join(".bashrc"), "PS1='P> '\n").unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("TERM", "xterm-256color")
            .env("VAANAM_PROMPT", "vaanam")
            .current_dir(&repo)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"exit\n").unwrap();
        }
        let _out = child.wait_with_output().unwrap();
        assert!(!repo.join("pwned").exists(), "branch name executed");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_prompt_exit_colour() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_exit_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        fs::write(home.join(".bashrc"), "PS1='P> '\n").unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("TERM", "xterm-256color")
            .env("VAANAM_PROMPT", "vaanam")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(b"false\nexit\n").unwrap();
        }
        let out = child.wait_with_output().unwrap();
        // a shell without a terminal prints its prompt on stderr
        let shown = String::from_utf8_lossy(&out.stderr);
        assert!(shown.contains("\u{1b}[38;5;10m \u{276f}"), "sign after success: {}", shown);
        assert!(shown.contains("\u{1b}[38;5;9m \u{276f}"), "sign after a failure: {}", shown);
        assert!(!shown.contains("\\["), "raw colour code: {}", shown);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_bash_prompt_old_path() {
        if !Path::new("/bin/bash").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_prompt_old_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let rc = dir.join("vaanam.bash");
        fs::write(&rc, BASH_SCRIPT).unwrap();
        fs::write(home.join(".bashrc"), "PS1='P> '\n").unwrap();
        let hist = home.join(".bash_history");
        fs::write(&hist, "").unwrap();
        let mut child = Command::new("/bin/bash")
            .arg("--rcfile")
            .arg(&rc)
            .arg("-i")
            .env("HOME", &home)
            .env("HISTFILE", &hist)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("TERM", "xterm-256color")
            .env("VAANAM_PROMPT", "vaanam")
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
        assert!(stdout.contains("vte.ext.vaanam.post=1|0|"), "missing post: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_zsh_prompt_vaanam() {
        if !Path::new("/bin/zsh").exists() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("vaanam_zsh_prompt_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let home = dir.join("home");
        fs::create_dir_all(&home).unwrap();
        let proj = home.join("proj");
        fs::create_dir_all(&proj).unwrap();
        let zdot = dir.join("zsh");
        fs::create_dir_all(&zdot).unwrap();
        fs::write(zdot.join(".zshenv"), ZSHENV_SCRIPT).unwrap();
        fs::write(zdot.join("vaanam.zsh"), ZSH_SCRIPT).unwrap();
        let mut child = Command::new("/bin/zsh")
            .arg("-i")
            .env("HOME", &home)
            .env("ZDOTDIR", &zdot)
            .env("VAANAM_SHELL_INTEGRATION", "1")
            .env("TERM", "xterm-256color")
            .env("VAANAM_PROMPT", "vaanam")
            .current_dir(&proj)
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
        assert!(stdout.contains("~/proj"), "zsh prompt folder missing: {}", stdout);
        assert!(stdout.contains("vte.ext.vaanam.post=1|0|"), "zsh missing post: {}", stdout);
        let _ = fs::remove_dir_all(&dir);
    }
}
