use std::collections::VecDeque;
use std::fs;
use std::io::Read;

use crate::os;
use crate::profiles;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Ssh,
    Mosh,
    Container,
    Named,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Front {
    pub pid: i32,
    pub via: Via,
    pub argv: Vec<String>,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Far {
    pub host: String,
    pub hop: Option<String>,
    pub path: Option<String>,
    pub via: Via,
    pub argv: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Local(Option<String>),
    Far(Far),
}

impl Place {
    pub fn local(&self) -> Option<&str> {
        match self {
            Place::Local(p) => p.as_deref(),
            Place::Far(_) => None,
        }
    }

    pub fn far(&self) -> Option<&Far> {
        match self {
            Place::Far(f) => Some(f),
            Place::Local(_) => None,
        }
    }
}

pub struct Scan {
    pub front: Option<Front>,
    pub at_shell: bool,
    pub mux: bool,
    pub inner: i32,
}

#[derive(Default)]
pub struct Track {
    seen: Option<String>,
    mark: Option<(String, Option<String>)>,
    first: Option<String>,
}

pub struct Facts<'a> {
    pub scan: &'a Scan,
    pub uri: Option<&'a str>,
    pub shell_dir: Option<String>,
    pub inner_dir: Option<String>,
    pub start_dir: Option<String>,
    pub names: &'a [String],
    pub is_dir: &'a dyn Fn(&str) -> bool,
    pub real: &'a dyn Fn(&str) -> Option<String>,
}

fn base_name(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

fn base_name_no_dash(s: &str) -> &str {
    let b = base_name(s);
    b.strip_prefix('-').unwrap_or(b)
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

pub fn clean_host(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
        .take(64)
        .collect()
}

pub fn clean_path(s: &str) -> Option<String> {
    if !s.starts_with('/') {
        return None;
    }
    if s.chars().count() > 1024 {
        return None;
    }
    if s.chars().any(|c| c.is_control() || is_invisible(c)) {
        return None;
    }
    Some(s.to_string())
}

pub fn split_uri(uri: &str) -> Option<(String, String)> {
    let rest = uri.strip_prefix("file:")?;
    let authority = if let Some(after) = rest.strip_prefix("//") {
        match after.find('/') {
            Some(i) => &after[..i],
            None => return None,
        }
    } else if rest.starts_with('/') {
        ""
    } else {
        return None;
    };
    let decoded = crate::term::uri_to_path(uri)?;
    let path = clean_path(&decoded)?;
    let mut host = clean_host(authority);
    if host.eq_ignore_ascii_case("localhost") {
        host.clear();
    }
    Some((host, path))
}

fn is_numeric_dots(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn first_label(s: &str) -> &str {
    s.split('.').next().unwrap_or(s)
}

pub fn is_local_name(host: &str, names: &[String]) -> bool {
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    for name in names {
        if host.eq_ignore_ascii_case(name) {
            return true;
        }
        if !is_numeric_dots(host) && !is_numeric_dots(name) {
            if first_label(host).eq_ignore_ascii_case(first_label(name)) {
                return true;
            }
        }
    }
    false
}

pub fn quote(word: &str) -> String {
    let safe = !word.is_empty()
        && word.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '@' | '%' | '_' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
        });
    if safe {
        return word.to_string();
    }
    let mut out = String::from("'");
    for c in word.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

fn is_interpreter(name: &str) -> bool {
    matches!(
        name,
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "perl" | "python" | "python3"
    )
}

fn is_ssh_like(name: &str) -> bool {
    matches!(name, "ssh" | "mosh" | "autossh")
}

fn before_takes_value(opt: &str) -> bool {
    matches!(
        opt,
        "-H" | "--host"
            | "-c"
            | "--context"
            | "--config"
            | "-l"
            | "--log-level"
            | "-n"
            | "--namespace"
            | "--kubeconfig"
            | "--cluster"
            | "--user"
    )
}

fn after_takes_value(opt: &str) -> bool {
    matches!(
        opt,
        "-e" | "--env"
            | "--env-file"
            | "-u"
            | "--user"
            | "-w"
            | "--workdir"
            | "--detach-keys"
            | "--name"
            | "--network"
            | "--net"
            | "-v"
            | "--volume"
            | "-p"
            | "--publish"
            | "--entrypoint"
            | "--hostname"
            | "-h"
            | "-l"
            | "--label"
            | "--mount"
            | "-n"
            | "--namespace"
            | "-c"
            | "--container"
    )
}

fn find_container_sub(argv: &[String]) -> Option<(usize, &str, bool)> {
    if argv.is_empty() {
        return None;
    }
    let prog = base_name(&argv[0]);
    let is_docker = matches!(prog, "docker" | "podman" | "nerdctl");
    let is_kube = matches!(prog, "kubectl" | "oc");
    if !is_docker && !is_kube {
        return None;
    }
    let mut i = 1usize;
    while i < argv.len() {
        let w = argv[i].as_str();
        if w == "container" && is_docker {
            i += 1;
            continue;
        }
        if w.starts_with('-') {
            if w.contains('=') {
                i += 1;
                continue;
            }
            if before_takes_value(w) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if is_docker {
            if w == "exec" || w == "run" {
                return Some((i, w, true));
            }
            return None;
        }
        if w == "exec" {
            return Some((i, w, false));
        }
        return None;
    }
    None
}

fn container_host(argv: &[String]) -> Option<String> {
    let (sub_idx, _, _) = find_container_sub(argv)?;
    let mut i = sub_idx + 1;
    while i < argv.len() {
        let w = argv[i].as_str();
        if w == "--" {
            i += 1;
            if i < argv.len() {
                let h = clean_host(&argv[i]);
                return if h.is_empty() { None } else { Some(h) };
            }
            return None;
        }
        if w.starts_with('-') {
            if w.contains('=') {
                i += 1;
                continue;
            }
            if after_takes_value(w) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        let h = clean_host(w);
        return if h.is_empty() { None } else { Some(h) };
    }
    None
}

pub fn front_of(argv: &[String]) -> Option<(Via, String)> {
    if argv.is_empty() {
        return None;
    }
    let mut start = 0usize;
    if argv.len() >= 2 {
        let a0 = base_name(&argv[0]);
        let a1 = base_name(&argv[1]);
        if is_interpreter(a0) && is_ssh_like(a1) {
            start = 1;
        }
    }
    if start >= argv.len() {
        return None;
    }
    let prog = base_name(&argv[start]);
    match prog {
        "ssh" | "autossh" => {
            let line = argv[start..]
                .iter()
                .map(|w| quote(w))
                .collect::<Vec<_>>()
                .join(" ");
            let host = profiles::ssh_hosts(&line)
                .into_iter()
                .next()
                .map(|h| clean_host(&h))
                .filter(|h| !h.is_empty())?;
            Some((Via::Ssh, host))
        }
        "mosh" => {
            let line = argv[start..]
                .iter()
                .map(|w| quote(w))
                .collect::<Vec<_>>()
                .join(" ");
            let host = profiles::ssh_hosts(&line)
                .into_iter()
                .next()
                .map(|h| clean_host(&h))
                .filter(|h| !h.is_empty())?;
            Some((Via::Mosh, host))
        }
        "mosh-client" => {
            let mut text: Option<&str> = None;
            let mut i = start + 1;
            while i + 1 < argv.len() {
                if argv[i] == "-#" {
                    text = Some(argv[i + 1].as_str());
                    break;
                }
                i += 1;
            }
            let host = if let Some(t) = text {
                let before = t.split(" | ").next().unwrap_or(t);
                let line = format!("mosh {}", before);
                profiles::ssh_hosts(&line)
                    .into_iter()
                    .next()
                    .map(|h| clean_host(&h))
                    .filter(|h| !h.is_empty())
                    .unwrap_or_else(|| "mosh".to_string())
            } else {
                "mosh".to_string()
            };
            Some((Via::Mosh, host))
        }
        "docker" | "podman" | "nerdctl" | "kubectl" | "oc" => {
            let host = container_host(&argv[start..])?;
            Some((Via::Container, host))
        }
        _ => None,
    }
}

fn is_short_cluster_with_c(arg: &str) -> bool {
    let rest = match arg.strip_prefix('-') {
        Some(r) => r,
        None => return false,
    };
    if rest.is_empty() || rest.starts_with('-') {
        return false;
    }
    rest.chars().all(|c| c.is_ascii_alphabetic()) && rest.contains('c')
}

fn is_open_shell(argv: &[String]) -> bool {
    if argv.is_empty() {
        return false;
    }
    let b = base_name_no_dash(&argv[0]);
    if !matches!(b, "bash" | "zsh" | "fish" | "sh" | "dash" | "ksh") {
        return false;
    }
    let mut i = 1usize;
    while i < argv.len() {
        let a = argv[i].as_str();
        if matches!(
            a,
            "--rcfile" | "--init-file" | "--init-command" | "-C" | "-O" | "-o"
        ) {
            i += 2;
            continue;
        }
        if !a.starts_with('-') {
            return false;
        }
        if a == "-c" || is_short_cluster_with_c(a) {
            return false;
        }
        i += 1;
    }
    true
}

fn passes(argv: &[String]) -> bool {
    if argv.is_empty() {
        return false;
    }
    let b = base_name_no_dash(&argv[0]);
    if matches!(
        b,
        "sudo" | "doas" | "su" | "sshpass" | "script" | "env" | "nohup" | "time" | "vaanam" | "vaanam-rs"
    ) {
        return true;
    }
    is_open_shell(argv)
}

fn read_cmdline(pid: i32) -> Vec<String> {
    let path = format!("/proc/{}/cmdline", pid);
    let f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let mut buf = Vec::new();
    let mut limited = f.take(16 * 1024);
    if limited.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let mut out: Vec<String> = buf
        .split(|&b| b == 0)
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    while matches!(out.last(), Some(s) if s.is_empty()) {
        out.pop();
    }
    out
}

fn read_children(pid: i32) -> Vec<i32> {
    let path = format!("/proc/{}/task/{}/children", pid, pid);
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    text.split_whitespace()
        .filter_map(|s| s.parse::<i32>().ok())
        .collect()
}

pub fn scan(shell_pid: i32, typed: Option<&str>) -> Scan {
    let fg = match os::foreground_pid(shell_pid) {
        Some(p) => p,
        None => {
            return Scan {
                front: None,
                at_shell: true,
                mux: false,
                inner: shell_pid,
            }
        }
    };
    if shell_pid <= 0 {
        return Scan {
            front: None,
            at_shell: true,
            mux: false,
            inner: shell_pid,
        };
    }

    if os::is_mac() {
        if fg == shell_pid {
            if let Some(name) = os::foreground_name(shell_pid) {
                let b = base_name(&name);
                let via = match b {
                    "ssh" => Some(Via::Ssh),
                    "mosh" | "mosh-client" => Some(Via::Mosh),
                    _ => None,
                };
                if let Some(via) = via {
                    let host = profiles::ssh_hosts(typed.unwrap_or(""))
                        .into_iter()
                        .next()
                        .map(|h| clean_host(&h))
                        .filter(|h| !h.is_empty())
                        .unwrap_or_else(|| clean_host(b));
                    return Scan {
                        front: Some(Front {
                            pid: fg,
                            via,
                            argv: Vec::new(),
                            host,
                        }),
                        at_shell: false,
                        mux: false,
                        inner: shell_pid,
                    };
                }
            }
            return Scan {
                front: None,
                at_shell: true,
                mux: false,
                inner: shell_pid,
            };
        }
        if let Some(name) = os::foreground_name(shell_pid) {
            let b = base_name(&name);
            let via = match b {
                "ssh" => Some(Via::Ssh),
                "mosh" | "mosh-client" => Some(Via::Mosh),
                _ => None,
            };
            if let Some(via) = via {
                let host = profiles::ssh_hosts(typed.unwrap_or(""))
                    .into_iter()
                    .next()
                    .map(|h| clean_host(&h))
                    .filter(|h| !h.is_empty())
                    .unwrap_or_else(|| clean_host(b));
                return Scan {
                    front: Some(Front {
                        pid: fg,
                        via,
                        argv: Vec::new(),
                        host,
                    }),
                    at_shell: false,
                    mux: false,
                    inner: shell_pid,
                };
            }
        }
        return Scan {
            front: None,
            at_shell: false,
            mux: false,
            inner: shell_pid,
        };
    }

    if fg == shell_pid {
        let argv = read_cmdline(shell_pid);
        if argv.is_empty() {
            return Scan {
                front: None,
                at_shell: true,
                mux: false,
                inner: shell_pid,
            };
        }
        if let Some((via, host)) = front_of(&argv) {
            return Scan {
                front: Some(Front {
                    pid: shell_pid,
                    via,
                    argv,
                    host,
                }),
                at_shell: false,
                mux: false,
                inner: shell_pid,
            };
        }
        if is_open_shell(&argv) {
            return Scan {
                front: None,
                at_shell: true,
                mux: false,
                inner: shell_pid,
            };
        }
        // Not an open shell: look at its children as for a foreground program.
        let mut front: Option<Front> = None;
        let mut mux = false;
        let mut inner = shell_pid;
        let mut queue: VecDeque<(i32, usize)> = VecDeque::new();
        for child in read_children(shell_pid) {
            queue.push_back((child, 1));
        }
        let mut count = 0usize;
        while let Some((pid, depth)) = queue.pop_front() {
            if count >= 24 {
                break;
            }
            count += 1;
            let argv = read_cmdline(pid);
            if argv.is_empty() {
                continue;
            }
            if let Some((via, host)) = front_of(&argv) {
                front = Some(Front {
                    pid,
                    via,
                    argv,
                    host,
                });
                break;
            }
            let b = base_name(&argv[0]);
            if b.starts_with("tmux") || b == "screen" {
                mux = true;
                continue;
            }
            if passes(&argv) {
                if is_open_shell(&argv) {
                    inner = pid;
                }
                if depth < 8 {
                    for child in read_children(pid) {
                        queue.push_back((child, depth + 1));
                    }
                }
            }
        }
        return Scan {
            front,
            at_shell: false,
            mux,
            inner,
        };
    }

    let mut front: Option<Front> = None;
    let mut mux = false;
    let mut inner = shell_pid;
    let mut queue: VecDeque<(i32, usize)> = VecDeque::new();
    queue.push_back((fg, 0));
    let mut count = 0usize;

    while let Some((pid, depth)) = queue.pop_front() {
        if count >= 24 {
            break;
        }
        count += 1;
        let argv = read_cmdline(pid);
        if argv.is_empty() {
            continue;
        }
        if let Some((via, host)) = front_of(&argv) {
            front = Some(Front {
                pid,
                via,
                argv,
                host,
            });
            break;
        }
        let b = base_name(&argv[0]);
        if b.starts_with("tmux") || b == "screen" {
            mux = true;
            continue;
        }
        if passes(&argv) {
            if is_open_shell(&argv) {
                inner = pid;
            }
            if depth < 8 {
                for child in read_children(pid) {
                    queue.push_back((child, depth + 1));
                }
            }
        }
    }

    Scan {
        front,
        at_shell: false,
        mux,
        inner,
    }
}

/// Is a local shell event a fake of the far side? `front`: pid of the ssh, mosh or container program in
/// front now. `known`: the far pid seen before (0 = none). `pane`: the process that the pane started.
/// `running`: the log holds a local command that has not ended.
pub fn forged(front: Option<i32>, known: i32, pane: i32, running: bool) -> bool {
    match front {
        None => false,
        Some(p) => p == known || p == pane || running,
    }
}

impl Track {
    pub fn local_event(&mut self, uri: Option<&str>) {
        self.seen = uri.map(|s| s.to_string());
        self.mark = None;
        self.first = None;
    }

    pub fn far_prompt(&mut self, host: &str, path: &str) {
        let h = clean_host(host);
        let p = clean_path(path);
        self.mark = Some((h.clone(), p));
        if self.first.is_none() && !h.is_empty() {
            self.first = Some(h);
        }
    }

    pub fn place(&mut self, f: &Facts) -> Place {
        let news: Option<(String, String)> = match f.uri {
            Some(u) if self.seen.as_deref() != Some(u) => split_uri(u),
            _ => None,
        };

        if f.scan.at_shell {
            let mut d = f.shell_dir.clone();
            if let Some(uri) = f.uri {
                if let Some((host, path)) = split_uri(uri) {
                    if is_local_name(&host, f.names) {
                        if let Some(shell_dir) = f.shell_dir.as_deref() {
                            if (f.real)(&path).as_deref() == Some(shell_dir) {
                                d = Some(path);
                            }
                        }
                    }
                }
            }
            if d.is_none() {
                d = f.start_dir.clone();
            }
            self.local_event(f.uri);
            return Place::Local(d);
        }

        if let Some(fr) = &f.scan.front {
            let (name, path) = if let Some((h, p)) = &self.mark {
                (h.clone(), p.clone())
            } else if let Some((h, p)) = &news {
                (h.clone(), Some(p.clone()))
            } else {
                (String::new(), None)
            };
            if self.first.is_none() && !name.is_empty() {
                self.first = Some(name.clone());
            }
            let hop = match &self.first {
                Some(first) if !name.is_empty() && !name.eq_ignore_ascii_case(first) => {
                    Some(name.clone())
                }
                _ => None,
            };
            return Place::Far(Far {
                host: fr.host.clone(),
                hop,
                path,
                via: fr.via,
                argv: fr.argv.clone(),
            });
        }

        if f.scan.mux {
            if let Some((h, p)) = &self.mark {
                if !h.is_empty() && !is_local_name(h, f.names) {
                    return Place::Far(Far {
                        host: h.clone(),
                        hop: None,
                        path: p.clone(),
                        via: Via::Named,
                        argv: Vec::new(),
                    });
                }
            }
            if let Some((h, p)) = &news {
                if !h.is_empty() && !is_local_name(h, f.names) {
                    return Place::Far(Far {
                        host: h.clone(),
                        hop: None,
                        path: Some(p.clone()),
                        via: Via::Named,
                        argv: Vec::new(),
                    });
                }
            }
            let d = f.shell_dir.clone().or_else(|| f.start_dir.clone());
            return Place::Local(d);
        }

        if let Some(inner_dir) = f.inner_dir.as_deref() {
            let mut d = inner_dir.to_string();
            if let Some((host, path)) = &news {
                if is_local_name(host, f.names) && (f.real)(path).as_deref() == Some(inner_dir) {
                    d = path.clone();
                }
            }
            return Place::Local(Some(d));
        }

        let candidate: Option<(&str, &str)> = if let Some((h, Some(p))) = &self.mark {
            Some((h.as_str(), p.as_str()))
        } else if let Some((h, p)) = &news {
            Some((h.as_str(), p.as_str()))
        } else {
            None
        };
        if let Some((name, path)) = candidate {
            if is_local_name(name, f.names) && (f.is_dir)(path) {
                return Place::Local(Some(path.to_string()));
            }
        }
        let d = f.shell_dir.clone().or_else(|| f.start_dir.clone());
        Place::Local(d)
    }
}

fn safe_folder(path: &str) -> bool {
    if path.is_empty() || path.chars().count() > 300 {
        return false;
    }
    path.chars().all(|c| {
        c.is_alphanumeric()
            || matches!(
                c,
                '/' | '.' | '_' | '-' | '+' | ',' | ':' | '@' | '%' | '=' | ' '
            )
    })
}

fn ssh_options(argv: &[String], host: &str) -> Option<(Vec<String>, String)> {
    let mut start = 0usize;
    if argv.len() >= 2 {
        let a0 = base_name(&argv[0]);
        let a1 = base_name(&argv[1]);
        if is_interpreter(a0) && is_ssh_like(a1) {
            start = 1;
        }
    }
    let mut i = start + 1;
    let mut opts: Vec<String> = Vec::new();
    let mut dest: Option<String> = None;
    let mut after_dest = false;
    let mut stop = false;
    while i < argv.len() && !stop {
        let w = argv[i].as_str();
        if w == "--" {
            i += 1;
            if !after_dest && i < argv.len() {
                dest = Some(argv[i].clone());
                i += 1;
            }
            after_dest = true;
            stop = true;
            continue;
        }
        if w.starts_with('-') && w != "-" {
            let mut chars = w.chars();
            let _ = chars.next();
            let rest: String = chars.collect();
            let mut j = 0usize;
            let bytes = rest.as_bytes();
            while j < bytes.len() {
                let c = bytes[j] as char;
                let keep_no = matches!(c, '4' | '6' | 'A' | 'a' | 'C' | 'K' | 'k' | 'q' | 'v' | 'X' | 'x' | 'Y' | 'y');
                let keep_val = matches!(c, 'B' | 'b' | 'c' | 'e' | 'F' | 'I' | 'i' | 'J' | 'l' | 'm' | 'o' | 'p' | 'P');
                let drop_val = matches!(c, 'D' | 'L' | 'R' | 'W' | 'O' | 'Q' | 'S' | 'E' | 'w');
                if keep_no {
                    opts.push(format!("-{}", c));
                    j += 1;
                } else if keep_val {
                    let val: String = if j + 1 < bytes.len() {
                        rest[j + 1..].to_string()
                    } else {
                        i += 1;
                        if i < argv.len() {
                            argv[i].clone()
                        } else {
                            String::new()
                        }
                    };
                    opts.push(format!("-{}", c));
                    if !val.is_empty() {
                        opts.push(val);
                    }
                    break;
                } else if drop_val {
                    if j + 1 >= bytes.len() {
                        i += 1;
                    }
                    break;
                } else {
                    j += 1;
                }
            }
            i += 1;
            continue;
        }
        if !after_dest {
            dest = Some(w.to_string());
            after_dest = true;
            i += 1;
            continue;
        }
        stop = true;
    }
    let dest = match dest {
        Some(d) => d,
        None => {
            if host.is_empty() || host.starts_with('-') {
                return None;
            }
            host.to_string()
        }
    };
    Some((opts, dest))
}

fn container_new_line(far: &Far) -> Option<String> {
    let (sub_idx, sub, is_docker) = find_container_sub(&far.argv)?;
    if sub == "run" {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i <= sub_idx {
        out.push(quote(&far.argv[i]));
        i += 1;
    }
    if is_docker && far.hop.is_none() {
        if let Some(path) = &far.path {
            if safe_folder(path) {
                out.push("-w".to_string());
                out.push(quote(path));
            }
        }
    }
    let mut seen_name = false;
    while i < far.argv.len() {
        let w = far.argv[i].as_str();
        if seen_name {
            out.push(quote(w));
            i += 1;
            continue;
        }
        if w == "-d" || w == "--detach" {
            i += 1;
            continue;
        }
        if w == "-w" || w == "--workdir" {
            i += 2;
            continue;
        }
        if w.starts_with("--workdir=") {
            i += 1;
            continue;
        }
        if w.starts_with('-') && w != "-" {
            if w.contains('=') {
                out.push(quote(w));
                i += 1;
                continue;
            }
            if after_takes_value(w) {
                out.push(quote(w));
                if i + 1 < far.argv.len() {
                    out.push(quote(&far.argv[i + 1]));
                }
                i += 2;
                continue;
            }
            out.push(quote(w));
            i += 1;
            continue;
        }
        seen_name = true;
        out.push(quote(w));
        i += 1;
    }
    Some(out.join(" "))
}

pub fn new_line(far: &Far) -> Option<String> {
    let line = match far.via {
        Via::Ssh => {
            let (opts, dest) = ssh_options(&far.argv, &far.host)?;
            let mut parts: Vec<String> = vec!["ssh".to_string()];
            for o in opts {
                parts.push(quote(&o));
            }
            let folder = far.path.as_deref().filter(|p| {
                far.hop.is_none() && safe_folder(p)
            });
            if folder.is_some() {
                parts.push("-t".to_string());
            }
            parts.push(quote(&dest));
            if let Some(path) = folder {
                let cd = if path.contains(' ') {
                    format!("cd '{}'", path.replace('\'', "'\\''"))
                } else {
                    format!("cd {}", path)
                };
                parts.push(format!("\"{} && exec \\$SHELL -l\"", cd));
            }
            parts.join(" ")
        }
        Via::Container => container_new_line(far)?,
        Via::Mosh => {
            if far.host.is_empty() || far.host.starts_with('-') {
                return None;
            }
            format!("mosh {}", quote(&far.host))
        }
        Via::Named => return None,
    };
    if line.chars().count() > 2000 {
        return None;
    }
    if line.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(line)
}

pub fn title(far: &Far) -> String {
    let mut s = far.host.clone();
    if let Some(hop) = &far.hop {
        s.push_str(" > ");
        s.push_str(hop);
    }
    if let Some(path) = &far.path {
        let last = path.rsplit('/').next().unwrap_or("");
        let part = if last.is_empty() { "/" } else { last };
        let cut: String = part.chars().take(40).collect();
        s.push_str(" \u{00B7} ");
        s.push_str(&cut);
    }
    s
}

pub fn full(far: &Far) -> String {
    let mut s = far.host.clone();
    if let Some(hop) = &far.hop {
        s.push('>');
        s.push_str(hop);
    }
    if let Some(path) = &far.path {
        s.push(':');
        s.push_str(path);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hostile_hosts() {
        assert_eq!(clean_host("a\u{1b}[31mb"), "a31mb");
        assert_eq!(clean_host("$(x)'\"; h"), "xh");
        assert_eq!(clean_host(&"a".repeat(10000)).chars().count(), 64);
    }

    #[test]
    fn hostile_paths() {
        assert_eq!(clean_path("/a\nb"), None);
        assert_eq!(clean_path("/a\u{1b}b"), None);
        assert_eq!(clean_path("/a\u{202E}b"), None);
        assert_eq!(clean_path(&format!("/{}", "a".repeat(10001))), None);
    }

    #[test]
    fn front_ssh_uri_is_far() {
        let scan = Scan {
            front: Some(Front {
                pid: 1,
                via: Via::Ssh,
                argv: v(&["ssh", "prod1"]),
                host: "prod1".to_string(),
            }),
            at_shell: false,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://LOCALNAME/home/me"),
            shell_dir: Some("/home/me".to_string()),
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        let p = t.place(&facts);
        assert!(matches!(p, Place::Far(_)));
    }

    #[test]
    fn uri_equal_seen_gives_no_path() {
        let scan = Scan {
            front: Some(Front {
                pid: 1,
                via: Via::Ssh,
                argv: v(&["ssh", "prod1"]),
                host: "prod1".to_string(),
            }),
            at_shell: false,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://prod1/srv/app"),
            shell_dir: None,
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        t.seen = Some("file://prod1/srv/app".to_string());
        let p = t.place(&facts);
        assert_eq!(p.far().and_then(|f| f.path.as_deref()), None);
    }

    #[test]
    fn at_shell_stale_far_uri_uses_shell_dir() {
        let scan = Scan {
            front: None,
            at_shell: true,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://prod1/srv/app"),
            shell_dir: Some("/home/me".to_string()),
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        let p = t.place(&facts);
        assert_eq!(p.local(), Some("/home/me"));
    }

    #[test]
    fn mux_local_and_far() {
        let scan = Scan {
            front: None,
            at_shell: false,
            mux: true,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://local/srv/app"),
            shell_dir: Some("/home/me".to_string()),
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        assert_eq!(t.place(&facts).local(), Some("/home/me"));

        let facts2 = Facts {
            scan: &scan,
            uri: Some("file://prod1/srv/app"),
            shell_dir: Some("/home/me".to_string()),
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t2 = Track::default();
        let p = t2.place(&facts2);
        assert!(matches!(p.far(), Some(f) if f.via == Via::Named && f.host == "prod1"));
    }

    #[test]
    fn root_shell_new_and_old_uri() {
        let scan = Scan {
            front: None,
            at_shell: false,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://local/srv/app"),
            shell_dir: Some("/home/me".to_string()),
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|p| p == "/srv/app",
            real: &|_| None,
        };
        let mut t = Track::default();
        assert_eq!(t.place(&facts).local(), Some("/srv/app"));

        let mut t2 = Track::default();
        t2.seen = Some("file://local/srv/app".to_string());
        assert_eq!(t2.place(&facts).local(), Some("/home/me"));
    }

    #[test]
    fn hop_after_second_name() {
        let scan = Scan {
            front: Some(Front {
                pid: 1,
                via: Via::Ssh,
                argv: v(&["ssh", "prod1"]),
                host: "prod1".to_string(),
            }),
            at_shell: false,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: None,
            shell_dir: None,
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        t.far_prompt("prod1", "/srv");
        let p1 = t.place(&facts);
        assert_eq!(p1.far().and_then(|f| f.hop.as_deref()), None);
        t.far_prompt("db2", "/srv");
        let p2 = t.place(&facts);
        assert_eq!(p2.far().and_then(|f| f.hop.as_deref()), Some("db2"));
    }

    #[test]
    fn front_of_cases() {
        assert_eq!(
            front_of(&v(&["ssh", "-p", "2222", "root@prod1"])),
            Some((Via::Ssh, "prod1".to_string()))
        );
        assert_eq!(
            front_of(&v(&["python3", "/x/ssh", "prod1"])),
            Some((Via::Ssh, "prod1".to_string()))
        );
        assert_eq!(
            front_of(&v(&["docker", "exec", "-it", "web", "bash"])),
            Some((Via::Container, "web".to_string()))
        );
        assert_eq!(
            front_of(&v(&["docker", "--context", "c", "exec", "-u", "root", "web", "sh"])),
            Some((Via::Container, "web".to_string()))
        );
        assert_eq!(
            front_of(&v(&["docker", "run", "--rm", "-it", "img"])),
            Some((Via::Container, "img".to_string()))
        );
        assert_eq!(front_of(&v(&["docker", "ps"])), None);
        assert_eq!(front_of(&v(&["git", "push"])), None);
    }

    #[test]
    fn open_shell_cases() {
        assert!(is_open_shell(&v(&["bash"])));
        assert!(is_open_shell(&v(&["-bash"])));
        assert!(is_open_shell(&v(&["bash", "-l"])));
        assert!(is_open_shell(&v(&["bash", "--rcfile", "/x"])));
        assert!(!is_open_shell(&v(&["bash", "x.sh"])));
        assert!(!is_open_shell(&v(&["bash", "-c", "x"])));
        assert!(!is_open_shell(&v(&["bash", "-lc", "x"])));
    }

    #[test]
    fn new_line_ssh_and_container() {
        let far = Far {
            host: "me@prod1".to_string(),
            hop: None,
            path: Some("/srv/app".to_string()),
            via: Via::Ssh,
            argv: v(&["ssh", "-p", "2222", "-L", "80:localhost:80", "me@prod1", "uptime"]),
        };
        assert_eq!(
            new_line(&far).as_deref(),
            Some("ssh -p 2222 -t me@prod1 \"cd /srv/app && exec \\$SHELL -l\"")
        );

        let far2 = Far {
            host: "me@prod1".to_string(),
            hop: None,
            path: Some("/x/$(y)".to_string()),
            via: Via::Ssh,
            argv: v(&["ssh", "-p", "2222", "me@prod1"]),
        };
        assert_eq!(new_line(&far2).as_deref(), Some("ssh -p 2222 me@prod1"));

        let far3 = Far {
            host: "me@prod1".to_string(),
            hop: Some("db2".to_string()),
            path: Some("/srv/app".to_string()),
            via: Via::Ssh,
            argv: v(&["ssh", "-p", "2222", "me@prod1"]),
        };
        assert_eq!(new_line(&far3).as_deref(), Some("ssh -p 2222 me@prod1"));

        let far4 = Far {
            host: "web".to_string(),
            hop: None,
            path: Some("/srv".to_string()),
            via: Via::Container,
            argv: v(&["docker", "exec", "-it", "web", "bash"]),
        };
        assert_eq!(
            new_line(&far4).as_deref(),
            Some("docker exec -w /srv -it web bash")
        );
    }

    #[test]
    fn front_host_comes_from_process() {
        let scan = Scan {
            front: Some(Front {
                pid: 1,
                via: Via::Ssh,
                argv: v(&["ssh", "prod1"]),
                host: "prod1".to_string(),
            }),
            at_shell: false,
            mux: false,
            inner: 0,
        };
        let names = v(&["local"]);
        let facts = Facts {
            scan: &scan,
            uri: Some("file://LOCALNAME/home/me"),
            shell_dir: None,
            inner_dir: None,
            start_dir: None,
            names: &names,
            is_dir: &|_| true,
            real: &|_| None,
        };
        let mut t = Track::default();
        let p = t.place(&facts);
        let f = p.far().expect("far");
        assert_eq!(f.host, "prod1");
        assert_eq!(f.path.as_deref(), Some("/home/me"));
        assert_eq!(f.hop, None);
    }

    #[test]
    fn ssh_options_stop_at_remote_command() {
        let far = Far {
            host: "prod1".to_string(),
            hop: None,
            path: None,
            via: Via::Ssh,
            argv: v(&["ssh", "prod1", "ls", "-l", "foo"]),
        };
        assert_eq!(new_line(&far).as_deref(), Some("ssh prod1"));
    }

    #[test]
    fn ssh_options_fall_back_to_host() {
        let far = Far {
            host: "prod1".to_string(),
            hop: None,
            path: None,
            via: Via::Ssh,
            argv: Vec::new(),
        };
        assert_eq!(new_line(&far).as_deref(), Some("ssh prod1"));
        let far2 = Far {
            host: "-bad".to_string(),
            hop: None,
            path: None,
            via: Via::Ssh,
            argv: Vec::new(),
        };
        assert_eq!(new_line(&far2), None);
    }

    #[test]
    fn ssh_folder_with_space() {
        let far = Far {
            host: "me@prod1".to_string(),
            hop: None,
            path: Some("/srv/my files".to_string()),
            via: Via::Ssh,
            argv: v(&["ssh", "-p", "2222", "me@prod1"]),
        };
        assert_eq!(
            new_line(&far).as_deref(),
            Some("ssh -p 2222 -t me@prod1 \"cd '/srv/my files' && exec \\$SHELL -l\"")
        );
    }

    #[test]
    fn container_keeps_words_after_name() {
        let far = Far {
            host: "web".to_string(),
            hop: None,
            path: None,
            via: Via::Container,
            argv: v(&["docker", "exec", "web", "ls", "-d", "/x"]),
        };
        assert_eq!(
            new_line(&far).as_deref(),
            Some("docker exec web ls -d /x")
        );
    }

    #[test]
    fn mosh_host_starting_with_dash() {
        let far = Far {
            host: "-oProxyCommand=x".to_string(),
            hop: None,
            path: None,
            via: Via::Mosh,
            argv: v(&["mosh", "-oProxyCommand=x"]),
        };
        assert_eq!(new_line(&far), None);
    }

    #[test]
    fn forged_cases() {
        assert!(!forged(None, 0, 100, false), "no front");
        assert!(forged(Some(200), 200, 100, false), "known far pid");
        assert!(forged(Some(100), 0, 100, false), "pane is the far program");
        assert!(forged(Some(200), 0, 100, true), "local command running");
        assert!(!forged(Some(200), 0, 100, false), "new ssh start");
    }

    #[test]
    fn scan_of_sleep_is_not_a_front() {
        let mut child = match std::process::Command::new("sleep").arg("5").spawn() {
            Ok(c) => c,
            Err(_) => return,
        };
        let pid = child.id() as i32;
        let scan = scan(pid, None);
        assert!(scan.front.is_none());
        let _ = child.kill();
        let _ = child.wait();
    }
}
