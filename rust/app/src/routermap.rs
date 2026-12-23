//! Map on-device router function calls to shell commands and app intents.
//! Port of vaanam/routermap.py.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::nl::{self, Answer, Intent, Router};

const APP_FUNCTIONS: &[&str] = &[
    "focus_start", "focus_break", "focus_skip", "focus_stop",
    "focus_where", "focus_jot", "focus_next",
    "theme", "ssh", "ping_clusters",
];

const NOTE: &str = "picked by the on-device model";

fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

fn guard(args: &Value, line: &str) -> bool {
    let obj = match args.as_object() {
        Some(o) => o,
        None => return false,
    };
    let ln = norm(line);
    for (k, v) in obj {
        let s = match v.as_str() {
            Some(s) => s,
            None => return false,
        };
        if s.is_empty() {
            continue;
        }
        if k == "target" && s == "all" {
            continue;
        }
        if !ln.contains(&norm(s)) {
            return false;
        }
    }
    true
}

fn port_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\d{1,5}$").unwrap())
}

fn n_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\d{1,4}$").unwrap())
}

fn unit_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9@._:-]{1,80}$").unwrap())
}

fn host_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9._-]{1,120}$").unwrap())
}

fn ctrl_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap())
}

fn pkg_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9.+-]{1,40}$").unwrap())
}

fn check_port(v: &str) -> Option<String> {
    if !port_re().is_match(v) {
        return None;
    }
    match v.parse::<i32>() {
        Ok(n) if n >= 1 && n <= 65535 => Some(v.to_string()),
        _ => None,
    }
}

fn check_n(v: &str) -> Option<String> {
    if !n_re().is_match(v) {
        return None;
    }
    match v.parse::<i32>() {
        Ok(n) if n >= 1 && n <= 500 => Some(v.to_string()),
        _ => None,
    }
}

fn check_unit(v: &str) -> Option<String> {
    if !unit_re().is_match(v) {
        return None;
    }
    Some(v.to_string())
}

fn check_host(v: &str) -> Option<String> {
    if !host_re().is_match(v) {
        return None;
    }
    Some(v.to_string())
}

fn check_text(v: &str) -> Option<String> {
    if v.chars().count() > 200 {
        return None;
    }
    if ctrl_re().is_match(v) {
        return None;
    }
    Some(v.to_string())
}

fn quote(v: &str) -> String {
    nl::shell_quote(v)
}

fn pattern(pid: &str, mac: bool) -> String {
    nl::pattern_cmd_by_id(pid, mac).unwrap_or_default()
}

fn answer(cmd: &str, title: &str) -> Answer {
    Answer::new(cmd, title, NOTE, "model", false, Vec::new())
}

fn unit_user(router: &Router, unit: &str) -> bool {
    let (rc, out) = (router.run)(&["systemctl", "--user", "cat", unit], router.timeout);
    rc == 0 && !out.is_empty()
}

fn gpu_status(router: &Router) -> String {
    if router.mac {
        return pattern("gpu-status", router.mac);
    }
    if router.has("nvidia-smi") {
        return pattern("gpu-status", router.mac);
    }
    if router.has("intel_gpu_top") {
        return "sudo intel_gpu_top".to_string();
    }
    "lspci -k | grep -EA3 'VGA|3D|Display'".to_string()
}

fn temperature(router: &Router) -> String {
    if router.mac {
        return pattern("temperature", router.mac);
    }
    if router.has("sensors") {
        return pattern("temperature", router.mac);
    }
    "cat /sys/class/thermal/thermal_zone*/temp".to_string()
}

fn extract_cmd(fname: &str) -> String {
    if fname.to_lowercase().ends_with(".zip") {
        pattern("extract-zip", false).replace("{file}", &nl::quote_path(fname))
    } else {
        pattern("extract-file", false).replace("{file}", &nl::quote_path(fname))
    }
}

fn find_cmd(name: &str) -> String {
    let tmpl = pattern("find-files", false);
    if tmpl.contains("'{name}'") {
        tmpl.replace("'{name}'", &quote(&format!("*{}*", name)))
    } else {
        tmpl.replace("{name}", &quote(name))
    }
}

fn grep_cmd(name: &str) -> String {
    pattern("grep-files", false).replace("{name}", &quote(name))
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(|v| v.as_str())
}

pub fn to_answer(router: &Router, name: &str, args: &Value, line: &str) -> Option<Answer> {
    if name.is_empty() || !args.is_object() {
        return None;
    }
    if APP_FUNCTIONS.contains(&name) || name == "shell" || name == "ask" {
        return None;
    }
    if !guard(args, line) {
        return None;
    }

    match name {
        "install" => {
            let tool = arg_str(args, "name")?;
            if tool.is_empty() {
                return None;
            }
            if let Some(a) = router.install(tool, false) {
                return Some(a);
            }
            if pkg_re().is_match(tool) {
                if router.mac {
                    if let Some(a) = router.brew_lookup(tool) {
                        return Some(a);
                    }
                } else {
                    if let Some(a) = router.apt_lookup(tool) {
                        return Some(a);
                    }
                    if let Some(a) = router.snap_lookup(tool) {
                        return Some(a);
                    }
                }
            }
            None
        }
        "uninstall" => {
            let tool = arg_str(args, "name")?;
            if tool.is_empty() {
                return None;
            }
            if let Some(a) = router.uninstall(tool, false) {
                return Some(a);
            }
            router.uninstall_lookup(tool)
        }
        "update_tool" => {
            let tool = arg_str(args, "name")?;
            if tool.is_empty() {
                return None;
            }
            router.update(tool, false)
        }
        "is_installed" => {
            let tool = arg_str(args, "name")?;
            if tool.is_empty() {
                return None;
            }
            router.check_installed(tool)
        }
        "update_system" => Some(answer(&pattern("update-system", router.mac), "update the system")),
        "reboot" => {
            if router.mac {
                Some(answer("sudo shutdown -r now", "reboot the system"))
            } else {
                Some(answer("systemctl reboot", "reboot the system"))
            }
        }
        "port_user" => {
            let port = check_port(arg_str(args, "port")?)?;
            Some(answer(
                &pattern("port-user", router.mac).replace("{port}", &port),
                &format!("what uses port {}", port),
            ))
        }
        "kill_port" => {
            let port = check_port(arg_str(args, "port")?)?;
            Some(answer(
                &pattern("kill-port", router.mac).replace("{port}", &port),
                &format!("stop what uses port {}", port),
            ))
        }
        "open_ports" => Some(answer(&pattern("open-ports", router.mac), "list listening ports")),
        "my_ip" => Some(answer(&pattern("my-ip", router.mac), "show local IP addresses")),
        "public_ip" => Some(answer(&pattern("public-ip", router.mac), "show the public IP address")),
        "default_route" => Some(answer(&pattern("default-route", router.mac), "show the default route")),
        "wifi_networks" => Some(answer(&pattern("wifi-networks", router.mac), "list Wi-Fi networks")),
        "ping_host" => {
            let host = check_host(arg_str(args, "host")?)?;
            Some(answer(
                &pattern("ping-host", router.mac).replace("{host}", &host),
                &format!("ping {}", host),
            ))
        }
        "disk_space" => Some(answer(&pattern("disk-space", router.mac), "show free disk space")),
        "biggest_files" => Some(answer(&pattern("biggest-files", router.mac), "show the largest files here")),
        "folder_sizes" => Some(answer(&pattern("folder-sizes", router.mac), "show folder sizes here")),
        "memory_usage" => Some(answer(&pattern("memory-usage", router.mac), "show memory usage")),
        "cpu_info" => Some(answer(&pattern("cpu-info", router.mac), "show CPU information")),
        "gpu_status" => Some(answer(&gpu_status(router), "show GPU status")),
        "temperature" => Some(answer(&temperature(router), "show temperatures")),
        "uptime" => Some(answer(&pattern("uptime", router.mac), "show uptime")),
        "kernel_version" => Some(answer(&pattern("kernel-version", router.mac), "show the kernel version")),
        "os_version" => Some(answer(&pattern("os-version", router.mac), "show the OS version")),
        "top_mem" => Some(answer(&pattern("top-mem", router.mac), "show top processes by memory")),
        "top_cpu" => Some(answer(&pattern("top-cpu", router.mac), "show top processes by CPU")),
        "extract" => {
            let fname = check_text(arg_str(args, "file")?)?;
            if fname.is_empty() {
                return None;
            }
            Some(answer(&extract_cmd(&fname), "extract an archive"))
        }
        "unit_status" => {
            let unit = check_unit(arg_str(args, "unit")?)?;
            let cmd = if router.mac {
                pattern("unit-status", router.mac).replace("{unit}", &unit)
            } else if unit_user(router, &unit) {
                format!("systemctl --user status {}", unit)
            } else {
                format!("sudo systemctl status {}", unit)
            };
            Some(answer(&cmd, &format!("show {} status", unit)))
        }
        "unit_restart" => {
            let unit = check_unit(arg_str(args, "unit")?)?;
            let cmd = if router.mac {
                pattern("unit-restart", router.mac).replace("{unit}", &unit)
            } else if unit_user(router, &unit) {
                format!("systemctl --user restart {}", unit)
            } else {
                format!("sudo systemctl restart {}", unit)
            };
            Some(answer(&cmd, &format!("restart {}", unit)))
        }
        "unit_logs" => {
            let unit = check_unit(arg_str(args, "unit")?)?;
            let cmd = if router.mac {
                pattern("unit-logs", router.mac).replace("{unit}", &unit)
            } else if unit_user(router, &unit) {
                format!("journalctl --user -u {} -n 100 --no-pager", unit)
            } else {
                format!("journalctl -u {} -n 100 --no-pager", unit)
            };
            Some(answer(&cmd, &format!("show logs of {}", unit)))
        }
        "failed_services" => Some(answer(&pattern("failed-services", router.mac), "list failed systemd units")),
        "list_services" => Some(answer(&pattern("list-services", router.mac), "list running services")),
        "who" => Some(answer(&pattern("who-logged-in", router.mac), "show who is logged in")),
        "list_usb" => Some(answer(&pattern("list-usb", router.mac), "list USB devices")),
        "list_disks" => Some(answer(&pattern("list-disks", router.mac), "list disks and partitions")),
        "show_path" => Some(answer(&pattern("show-path", router.mac), "show PATH entries")),
        "git_undo_commit" => Some(answer(&pattern("git-undo-commit", router.mac), "undo the last git commit")),
        "git_changes" => Some(answer(&pattern("git-changes", router.mac), "show git status and changed files")),
        "git_log" => {
            let n = check_n(arg_str(args, "n")?)?;
            Some(answer(
                &pattern("git-log", router.mac).replace("{n}", &n),
                &format!("show the last {} commits", n),
            ))
        }
        "find_files" => {
            let word = check_text(arg_str(args, "name")?)?;
            if word.is_empty() {
                return None;
            }
            Some(answer(&find_cmd(&word), "find files by name"))
        }
        "grep_files" => {
            let word = check_text(arg_str(args, "name")?)?;
            if word.is_empty() {
                return None;
            }
            Some(answer(&grep_cmd(&word), "search for text in files"))
        }
        "docker_ps" => Some(answer(&pattern("docker-ps", router.mac), "list running containers")),
        "docker_ps_all" => Some(answer(&pattern("docker-ps-all", router.mac), "list all containers")),
        "docker_cleanup" => Some(answer(&pattern("docker-cleanup", router.mac), "remove unused docker data")),
        "python_venv" => Some(answer(&pattern("python-venv", router.mac), "create and activate a Python venv")),
        _ => None,
    }
}

pub fn to_intent(name: &str, args: &Value, line: &str) -> Option<Intent> {
    if name.is_empty() || !args.is_object() {
        return None;
    }
    if !APP_FUNCTIONS.contains(&name) {
        return None;
    }
    if !guard(args, line) {
        return None;
    }

    match name {
        "theme" => {
            let tname = arg_str(args, "name")?;
            if !crate::themes::ORDER.iter().any(|x| *x == tname) {
                return None;
            }
            Some(Intent { name: "theme".to_string(), query: tname.to_string() })
        }
        "ssh" => {
            let host = check_host(arg_str(args, "host")?)?;
            Some(Intent { name: "ssh".to_string(), query: host })
        }
        "ping_clusters" => {
            let target = arg_str(args, "target")?;
            if target.is_empty() {
                return None;
            }
            let target = if target == "all" {
                target.to_string()
            } else {
                check_host(target)?
            };
            Some(Intent { name: "ping".to_string(), query: target })
        }
        "focus_start" => {
            let goal = check_text(arg_str(args, "goal")?)?;
            if goal.is_empty() {
                return None;
            }
            Some(Intent { name: "focus".to_string(), query: format!("start {}", goal) })
        }
        "focus_break" => Some(Intent { name: "focus".to_string(), query: "break".to_string() }),
        "focus_skip" => Some(Intent { name: "focus".to_string(), query: "skip".to_string() }),
        "focus_stop" => Some(Intent { name: "focus".to_string(), query: "stop".to_string() }),
        "focus_where" => Some(Intent { name: "focus".to_string(), query: "where".to_string() }),
        "focus_jot" => {
            let text = check_text(arg_str(args, "text")?)?;
            if text.is_empty() {
                return None;
            }
            Some(Intent { name: "focus".to_string(), query: format!("jot {}", text) })
        }
        "focus_next" => Some(Intent { name: "focus".to_string(), query: "next".to_string() }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nl::{Router, WhichFn, RunFn};

    fn fake_run(_argv: &[&str], _timeout: f64) -> (i32, String) {
        (1, String::new())
    }

    fn mk(mac: bool) -> Router {
        let which: WhichFn = Box::new(|_| None);
        let run: RunFn = Box::new(fake_run);
        Router::with(which, run, mac)
    }

    fn args(pairs: &[(&str, &str)]) -> Value {
        let mut m = serde_json::Map::new();
        for (k, v) in pairs {
            m.insert(k.to_string(), Value::String(v.to_string()));
        }
        Value::Object(m)
    }

    #[test]
    fn t_port_user() {
        let r = mk(false);
        let a = to_answer(&r, "port_user", &args(&[("port", "8080")]), "what uses port 8080").unwrap();
        assert!(a.command.contains("8080"));
        assert_eq!(a.source, "model");
        assert!(!a.confident);
    }

    #[test]
    fn t_port_bad() {
        let r = mk(false);
        assert!(to_answer(&r, "port_user", &args(&[("port", "99999")]), "port 99999").is_none());
        assert!(to_answer(&r, "port_user", &args(&[("port", "abc")]), "port abc").is_none());
    }

    #[test]
    fn t_kill_port() {
        let r = mk(false);
        let a = to_answer(&r, "kill_port", &args(&[("port", "8080")]), "kill port 8080").unwrap();
        assert!(a.command.contains("8080"));
    }

    #[test]
    fn t_ping_host() {
        let r = mk(false);
        let a = to_answer(&r, "ping_host", &args(&[("host", "example.com")]), "ping example.com").unwrap();
        assert!(a.command.contains("example.com"));
    }

    #[test]
    fn t_ping_bad_host() {
        let r = mk(false);
        assert!(to_answer(&r, "ping_host", &args(&[("host", "bad host")]), "ping bad host").is_none());
    }

    #[test]
    fn t_unit_status() {
        let r = mk(false);
        let a = to_answer(&r, "unit_status", &args(&[("unit", "nginx")]), "status of nginx").unwrap();
        assert!(a.command.contains("nginx"));
    }

    #[test]
    fn t_unit_bad() {
        let r = mk(false);
        assert!(to_answer(&r, "unit_status", &args(&[("unit", "bad unit")]), "status of bad unit").is_none());
    }

    #[test]
    fn t_git_log() {
        let r = mk(false);
        let a = to_answer(&r, "git_log", &args(&[("n", "5")]), "git last 5 commits").unwrap();
        assert!(a.command.contains("5"));
    }

    #[test]
    fn t_git_log_bad() {
        let r = mk(false);
        assert!(to_answer(&r, "git_log", &args(&[("n", "0")]), "git last 0 commits").is_none());
        assert!(to_answer(&r, "git_log", &args(&[("n", "99999")]), "git last 99999 commits").is_none());
    }

    #[test]
    fn t_extract_zip() {
        let r = mk(false);
        let a = to_answer(&r, "extract", &args(&[("file", "a.zip")]), "extract a.zip").unwrap();
        assert!(a.command.contains("unzip"));
    }

    #[test]
    fn t_extract_tar() {
        let r = mk(false);
        let a = to_answer(&r, "extract", &args(&[("file", "a.tar.gz")]), "extract a.tar.gz").unwrap();
        assert!(a.command.contains("tar"));
    }

    #[test]
    fn t_extract_bad() {
        let r = mk(false);
        assert!(to_answer(&r, "extract", &args(&[("file", "a\nb")]), "extract a\nb").is_none());
    }

    #[test]
    fn t_find_files() {
        let r = mk(false);
        let a = to_answer(&r, "find_files", &args(&[("name", "foo")]), "find files named foo").unwrap();
        assert!(a.command.contains("foo"));
    }

    #[test]
    fn t_grep_files() {
        let r = mk(false);
        let a = to_answer(&r, "grep_files", &args(&[("name", "foo")]), "grep for foo in files").unwrap();
        assert!(a.command.contains("foo"));
    }

    #[test]
    fn t_guard_rejects() {
        let r = mk(false);
        assert!(to_answer(&r, "port_user", &args(&[("port", "8080")]), "what uses port 9999").is_none());
    }

    #[test]
    fn t_install_recipe() {
        let r = mk(false);
        let a = to_answer(&r, "install", &args(&[("name", "codex")]), "install codex").unwrap();
        assert!(a.command.contains("codex"));
    }

    #[test]
    fn t_intent_ssh() {
        let i = to_intent("ssh", &args(&[("host", "nas")]), "ssh nas").unwrap();
        assert_eq!(i.name, "ssh");
        assert_eq!(i.query, "nas");
    }

    #[test]
    fn t_intent_focus() {
        let i = to_intent("focus_start", &args(&[("goal", "write code")]), "focus on write code").unwrap();
        assert_eq!(i.name, "focus");
        assert_eq!(i.query, "start write code");
    }

    // review-fix: focus_start and focus_jot accept empty or control-char text
    #[test]
    fn t_intent_focus_text_checked() {
        assert!(to_intent("focus_start", &args(&[("goal", "")]), "focus").is_none());
        assert!(to_intent("focus_jot", &args(&[("text", "a\nb")]), "jot a\nb").is_none());
    }

    #[test]
    fn t_intent_ping() {
        let i = to_intent("ping_clusters", &args(&[("target", "all")]), "ping all clusters").unwrap();
        assert_eq!(i.name, "ping");
        assert_eq!(i.query, "all");
    }

    #[test]
    fn t_intent_bad_host() {
        assert!(to_intent("ssh", &args(&[("host", "bad host")]), "ssh bad host").is_none());
    }
}
