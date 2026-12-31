use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub name: String,
    pub shell: Option<String>,
    pub command: Option<String>,
    pub folder: Option<String>,
    pub colours: Option<String>,
    pub sky: Option<String>,
    pub font_size: Option<f64>,
    pub env: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub host: Option<String>,
    pub folder: Option<String>,
    pub colours: String,
}

fn non_empty_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn valid_env_name(name: &str) -> bool {
    if !valid_name(name) {
        return false;
    }
    if name == "TERM" || name == "COLORTERM" || name == "TERM_PROGRAM" {
        return false;
    }
    if name.starts_with("VAANAM") {
        return false;
    }
    true
}

fn env_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            if s.contains('\0') {
                None
            } else {
                Some(s.clone())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "true".to_string() } else { "false".to_string() }),
        _ => None,
    }
}

fn parse_env(v: Option<&Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(Value::Object(map)) = v {
        for (k, val) in map {
            if !valid_env_name(k) {
                continue;
            }
            if let Some(s) = env_value(val) {
                out.push((k.clone(), s));
            }
        }
    }
    out
}

fn parse_profile_object(name: &str, obj: &serde_json::Map<String, Value>) -> Option<Profile> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(|c| c.is_control()) {
        return None;
    }

    let shell = non_empty_string(obj.get("shell"));
    let command = match non_empty_string(obj.get("command")) {
        Some(c) if !c.chars().any(|ch| ch.is_control()) => Some(c),
        _ => None,
    };
    let folder = non_empty_string(obj.get("folder"));
    let colours = non_empty_string(obj.get("colours"));
    let sky = non_empty_string(obj.get("sky"));

    let font_size = match obj.get("font_size") {
        Some(Value::Number(n)) => n.as_f64().map(|f| {
            if f.is_finite() {
                f.clamp(6.0, 40.0)
            } else {
                6.0
            }
        }),
        _ => None,
    };

    let env = parse_env(obj.get("env"));

    Some(Profile {
        name: name.to_string(),
        shell,
        command,
        folder,
        colours,
        sky,
        font_size,
        env,
    })
}

fn push_profile(out: &mut Vec<Profile>, seen: &mut Vec<String>, p: Profile) {
    if out.len() >= 64 {
        return;
    }
    let key = p.name.to_lowercase();
    if seen.iter().any(|s| s == &key) {
        return;
    }
    seen.push(key);
    out.push(p);
}

pub fn parse_profiles(v: Option<&Value>) -> Vec<Profile> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    match v {
        Some(Value::Array(arr)) => {
            for item in arr {
                if out.len() >= 64 {
                    break;
                }
                if let Value::Object(obj) = item {
                    if let Some(Value::String(name)) = obj.get("name") {
                        if let Some(p) = parse_profile_object(name, obj) {
                            push_profile(&mut out, &mut seen, p);
                        }
                    }
                }
            }
        }
        Some(Value::Object(map)) => {
            for (name, item) in map {
                if out.len() >= 64 {
                    break;
                }
                if let Value::Object(obj) = item {
                    if let Some(p) = parse_profile_object(name, obj) {
                        push_profile(&mut out, &mut seen, p);
                    }
                }
            }
        }
        _ => {}
    }

    out
}

pub fn parse_rules(v: Option<&Value>) -> Vec<Rule> {
    let mut out = Vec::new();
    if let Some(Value::Array(arr)) = v {
        for item in arr {
            if out.len() >= 200 {
                break;
            }
            if let Value::Object(obj) = item {
                let colours = match obj.get("colours") {
                    Some(Value::String(s)) if !s.is_empty() => s.clone(),
                    _ => continue,
                };
                let host = non_empty_string(obj.get("host"));
                let folder = non_empty_string(obj.get("folder"));
                if host.is_none() && folder.is_none() {
                    continue;
                }
                out.push(Rule {
                    host,
                    folder,
                    colours,
                });
            }
        }
    }
    out
}

pub fn find<'a>(all: &'a [Profile], name: &str) -> Option<&'a Profile> {
    if let Some(p) = all.iter().find(|p| p.name == name) {
        return Some(p);
    }
    let lower = name.to_lowercase();
    all.iter().find(|p| p.name.to_lowercase() == lower)
}

pub fn expand_home(path: &str, home: &str) -> String {
    if path == "~" {
        return home.to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if home.is_empty() {
            return format!("/{}", rest);
        }
        if home.ends_with('/') {
            return format!("{}{}", home, rest);
        }
        return format!("{}/{}", home, rest);
    }
    path.to_string()
}

fn format_font_size(v: f64) -> String {
    format!("{}", v)
}

pub fn summary(p: &Profile) -> String {
    let mut parts: Vec<String> = Vec::new();

    if let Some(c) = &p.command {
        if !c.is_empty() {
            parts.push(c.clone());
        }
    } else if let Some(s) = &p.shell {
        if !s.is_empty() {
            parts.push(s.clone());
        }
    }

    if let Some(f) = &p.folder {
        if !f.is_empty() {
            parts.push(f.clone());
        }
    }
    if let Some(c) = &p.colours {
        if !c.is_empty() {
            parts.push(c.clone());
        }
    }
    if let Some(s) = &p.sky {
        if !s.is_empty() {
            parts.push(s.clone());
        }
    }
    if let Some(fs) = p.font_size {
        parts.push(format_font_size(fs));
    }
    if !p.env.is_empty() {
        if p.env.len() == 1 {
            parts.push("1 variable".to_string());
        } else {
            parts.push(format!("{} variables", p.env.len()));
        }
    }

    parts.join(" \u{00b7} ")
}

pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star: Option<usize> = None;
    let mut match_i = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            match_i = ti;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_i += 1;
            ti = match_i;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Sep,
}

fn tokenize(line: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                while let Some(ch) = chars.next() {
                    if ch == '\'' {
                        break;
                    }
                    word.push(ch);
                }
            }
            '"' => {
                started = true;
                while let Some(ch) = chars.next() {
                    if ch == '"' {
                        break;
                    }
                    if ch == '\\' {
                        if let Some(next) = chars.next() {
                            word.push(next);
                        }
                    } else {
                        word.push(ch);
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            ' ' | '\t' | '\r' => {
                if started {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    started = false;
                }
            }
            ';' | '\n' | '(' | ')' => {
                if started {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    started = false;
                }
                tokens.push(Token::Sep);
            }
            '&' | '|' => {
                if started {
                    tokens.push(Token::Word(std::mem::take(&mut word)));
                    started = false;
                }
                if let Some(&next) = chars.peek() {
                    if next == c {
                        chars.next();
                    }
                }
                tokens.push(Token::Sep);
            }
            _ => {
                started = true;
                word.push(c);
            }
        }
    }

    if started {
        tokens.push(Token::Word(word));
    }
    tokens
}

fn basename(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn is_assignment(word: &str) -> bool {
    if let Some(eq) = word.find('=') {
        let name = &word[..eq];
        valid_name(name)
    } else {
        false
    }
}

fn takes_value(ch: char, program: &str) -> bool {
    matches!(
        ch,
        'B' | 'b'
            | 'c'
            | 'D'
            | 'E'
            | 'e'
            | 'F'
            | 'I'
            | 'i'
            | 'J'
            | 'L'
            | 'l'
            | 'm'
            | 'O'
            | 'o'
            | 'p'
            | 'P'
            | 'Q'
            | 'R'
            | 'S'
            | 'W'
            | 'w'
    ) || (program == "autossh" && ch == 'M')
}

fn skip_ssh_options(words: &[String], start: usize, program: &str) -> usize {
    let mut i = start;
    while i < words.len() {
        let w = &words[i];
        if w == "--" {
            return i + 1;
        }
        if w.starts_with("--") {
            i += 1;
            continue;
        }
        if w.starts_with('-') && w.len() > 1 {
            let rest = &w[1..];
            let mut need_next = false;
            for (idx, ch) in rest.chars().enumerate() {
                if takes_value(ch, program) {
                    if idx + 1 == rest.chars().count() {
                        need_next = true;
                    }
                    break;
                }
            }
            i += 1;
            if need_next && i < words.len() {
                i += 1;
            }
            continue;
        }
        break;
    }
    i
}

fn parse_target(target: &str) -> Option<String> {
    let mut s = target;
    let is_ssh_url = s.starts_with("ssh://");
    if is_ssh_url {
        s = &s[6..];
    }
    if let Some(at) = s.rfind('@') {
        s = &s[at + 1..];
    }
    if is_ssh_url {
        if let Some(slash) = s.find('/') {
            s = &s[..slash];
        }
        if s.starts_with('[') {
            if let Some(end) = s.find(']') {
                s = &s[1..end];
            } else {
                return None;
            }
        } else if let Some(colon) = s.find(':') {
            s = &s[..colon];
        }
    } else if s.starts_with('[') {
        if let Some(end) = s.find(']') {
            s = &s[1..end];
        } else {
            return None;
        }
    }
    let s = s.trim();
    if s.is_empty() || s.starts_with('-') {
        return None;
    }
    Some(s.to_lowercase())
}

fn process_command(words: &[String], out: &mut Vec<String>) {
    let mut i = 0usize;
    while i < words.len() && is_assignment(&words[i]) {
        i += 1;
    }

    loop {
        if i >= words.len() {
            return;
        }
        let base = basename(&words[i]);
        if matches!(
            base,
            "sudo" | "exec" | "command" | "time" | "env" | "nohup" | "builtin"
        ) {
            i += 1;
            while i < words.len() {
                let w = &words[i];
                if !w.starts_with('-') {
                    break;
                }
                let takes_next = match base {
                    "sudo" => matches!(
                        w.as_str(),
                        "-u" | "-g" | "-h" | "-p" | "-C" | "-T" | "-U" | "-r" | "-t"
                    ),
                    "env" => matches!(w.as_str(), "-u" | "-C"),
                    "exec" => w == "-a",
                    _ => false,
                };
                i += if takes_next { 2 } else { 1 };
            }
            while i < words.len() && is_assignment(&words[i]) {
                i += 1;
            }
            continue;
        }
        if base == "sshpass" {
            i += 1;
            while i < words.len() {
                let w = &words[i];
                if w == "-p" || w == "-f" {
                    i += 2;
                } else if w == "-e" {
                    i += 1;
                } else if w.starts_with("-p") || w.starts_with("-f") {
                    i += 1;
                } else if w.starts_with('-') {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        if base == "kitten" && i + 1 < words.len() && basename(&words[i + 1]) == "ssh" {
            i += 1;
            continue;
        }
        if base == "kitty"
            && i + 2 < words.len()
            && words[i + 1] == "+kitten"
            && basename(&words[i + 2]) == "ssh"
        {
            i += 2;
            continue;
        }
        break;
    }

    if i >= words.len() {
        return;
    }

    let program = basename(&words[i]);
    if !matches!(program, "ssh" | "mosh" | "autossh" | "slogin" | "et") {
        return;
    }

    let target_idx = skip_ssh_options(words, i + 1, program);
    if target_idx >= words.len() {
        return;
    }
    if let Some(host) = parse_target(&words[target_idx]) {
        if out.len() < 8 {
            out.push(host);
        }
    }
}

pub fn ssh_hosts(line: &str) -> Vec<String> {
    let truncated: String = line.chars().take(4000).collect();
    let tokens = tokenize(&truncated);
    let mut out = Vec::new();
    let mut command: Vec<String> = Vec::new();

    for tok in tokens {
        match tok {
            Token::Word(w) => command.push(w),
            Token::Sep => {
                if !command.is_empty() {
                    process_command(&command, &mut out);
                    command.clear();
                }
            }
        }
    }
    if !command.is_empty() {
        process_command(&command, &mut out);
    }
    out
}

pub fn host_names(host: &str, config: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    let lower = host.to_lowercase();
    if !lower.is_empty() {
        out.push(lower.clone());
    }
    for (alias, real) in config {
        if alias.eq_ignore_ascii_case(&lower) || alias.to_lowercase() == lower {
            let r = real.to_lowercase();
            if !r.is_empty() && !out.iter().any(|x| x == &r) {
                out.push(r);
            }
        }
    }
    out
}

fn is_digits_and_dots(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

fn host_matches(pattern: &str, hosts: &[String]) -> bool {
    let pat = pattern.to_lowercase();
    for h in hosts {
        let h_lower = h.to_lowercase();
        if glob(&pat, &h_lower) {
            return true;
        }
        if !pat.contains('.') && h_lower.contains('.') && !is_digits_and_dots(&h_lower) {
            if let Some(first) = h_lower.split('.').next() {
                if glob(&pat, first) {
                    return true;
                }
            }
        }
    }
    false
}

fn folder_matches(rule_folder: &str, folder: &str, home: &str) -> bool {
    let rf = expand_home(rule_folder, home);
    let rf = rf.trim_end_matches('/');
    let f = expand_home(folder, home);
    let f = f.trim_end_matches('/');
    if f == rf {
        return true;
    }
    if let Some(rest) = f.strip_prefix(rf) {
        if rest.starts_with('/') {
            return true;
        }
    }
    glob(rf, f)
}

pub fn pick<'a>(
    rules: &'a [Rule],
    hosts: &[String],
    folder: Option<&str>,
    home: &str,
) -> Option<&'a str> {
    for rule in rules {
        if let Some(host_pat) = &rule.host {
            if host_matches(host_pat, hosts) {
                return Some(&rule.colours);
            }
            continue;
        }
        if let Some(rule_folder) = &rule.folder {
            if !hosts.is_empty() {
                continue;
            }
            if let Some(f) = folder {
                if folder_matches(rule_folder, f, home) {
                    return Some(&rule.colours);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ssh_hosts_table() {
        let cases: &[(&str, &[&str])] = &[
            ("ssh prod1", &["prod1"]),
            ("ssh -p 2222 root@prod1 uptime", &["prod1"]),
            ("FOO=1 sudo ssh -i ~/k u@h.example.org", &["h.example.org"]),
            ("cd x && ssh h", &["h"]),
            ("echo ssh h", &[]),
            ("ssh-add h", &[]),
            ("git push", &[]),
            ("ssh -J jump prod", &["prod"]),
            ("ssh -L 80:localhost:80 h", &["h"]),
            ("ssh 'a b'", &["a b"]),
            ("mosh --ssh=\"ssh -p 1\" h", &["h"]),
            ("ssh", &[]),
            ("ssh -V", &[]),
            ("ssh \"unbalanced", &["unbalanced"]),
            ("ssh \u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}", &["\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}"]),
            ("sudo -u root ssh prod", &["prod"]),
            ("time -p ssh h", &["h"]),
            ("kitten ssh h", &["h"]),
            ("kitty +kitten ssh h", &["h"]),
            ("sshpass -p x ssh h", &["h"]),
            ("sshpass -pX ssh h", &["h"]),
            ("ssh -tp 22 h", &["h"]),
            ("ssh -p2222 h", &["h"]),
            ("ssh -- h", &["h"]),
            ("ssh -o ProxyCommand=x h", &["h"]),
            ("ssh ssh://user@host:2222/", &["host"]),
            ("ssh [::1]", &["::1"]),
            ("ssh -l user prod", &["prod"]),
            ("autossh -M 0 prod", &["prod"]),
            ("ssh -", &[]),
            ("ssh -p 22", &[]),
            ("env -u FOO ssh h", &["h"]),
            ("exec -a name ssh h", &["h"]),
            ("ssh h1; ssh h2", &["h1", "h2"]),
            ("ssh h1 | ssh h2", &["h1", "h2"]),
            ("ssh -o \"ProxyCommand=ssh jump\" h", &["h"]),
            ("ssh -W host:22 h", &["h"]),
        ];
        let mut wrong = Vec::new();
        for (line, want) in cases {
            let got = ssh_hosts(line);
            let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
            if got != want {
                wrong.push(format!("{:?}: got {:?}, want {:?}", line, got, want));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn parse_profiles_good_and_bad() {
        let v = json!([
            {"name": " Work ", "shell": "/bin/zsh", "colours": "nord", "font_size": 99,
             "env": {"APP_ENV": "dev", "TERM": "x", "VAANAM_X": "y", "1BAD": "z", "N": 3}},
            {"name": "work", "shell": "/bin/sh"},
            {"name": "", "shell": "/bin/sh"},
            {"name": "Bad\nName"},
            {"name": "Logs", "command": "journalctl -f"},
            {"name": "BadCmd", "command": "a\nb"}
        ]);
        let ps = parse_profiles(Some(&v));
        assert_eq!(ps.len(), 3);
        assert_eq!(ps[0].name, "Work");
        assert_eq!(ps[0].font_size, Some(40.0));
        assert_eq!(ps[0].env, vec![("APP_ENV".to_string(), "dev".to_string()), ("N".to_string(), "3".to_string())]);
        assert_eq!(ps[1].command.as_deref(), Some("journalctl -f"));
        assert_eq!(ps[2].name, "BadCmd");
        assert_eq!(ps[2].command, None);
        let obj = json!({"A": {"shell": "/bin/sh"}, "a": {"shell": "/bin/zsh"}});
        let ps = parse_profiles(Some(&obj));
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].name, "A");
    }

    #[test]
    fn parse_rules_and_find() {
        let v = json!([
            {"host": "prod*", "colours": "production"},
            {"folder": "~/live", "colours": "production"},
            {"host": "x"},
            {"colours": "c"}
        ]);
        let rs = parse_rules(Some(&v));
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].colours, "production");
        let ps = vec![
            Profile { name: "Work".to_string(), ..Default::default() },
            Profile { name: "Logs".to_string(), ..Default::default() },
        ];
        assert_eq!(find(&ps, "Work").map(|p| p.name.as_str()), Some("Work"));
        assert_eq!(find(&ps, "logs").map(|p| p.name.as_str()), Some("Logs"));
        assert!(find(&ps, "nope").is_none());
    }

    #[test]
    fn expand_home_cases() {
        assert_eq!(expand_home("~", "/home/u"), "/home/u");
        assert_eq!(expand_home("~/x", "/home/u"), "/home/u/x");
        assert_eq!(expand_home("~/x", "/home/u/"), "/home/u/x");
        assert_eq!(expand_home("/abs", "/home/u"), "/abs");
    }

    #[test]
    fn summary_hides_env_values() {
        let p = Profile {
            name: "P".to_string(),
            command: Some("cmd".to_string()),
            folder: Some("~/w".to_string()),
            colours: Some("nord".to_string()),
            env: vec![("SECRET".to_string(), "hunter2".to_string()), ("B".to_string(), "x".to_string())],
            ..Default::default()
        };
        let s = summary(&p);
        assert!(s.contains("cmd"));
        assert!(s.contains("2 variables"));
        assert!(!s.contains("hunter2"));
        assert!(!s.contains("SECRET"));
    }

    #[test]
    fn glob_cases() {
        assert!(glob("*", "*a"));
        assert!(!glob("*a*a*a*a*b", &"a".repeat(20000)));
        assert!(glob("prod*", "prod1.example.org"));
        assert!(!glob("a?c", "ac"));
    }

    #[test]
    fn host_names_cases() {
        let cfg = vec![("prod".to_string(), "prod1.example.org".to_string())];
        let names = host_names("PROD", &cfg);
        assert_eq!(names, vec!["prod".to_string(), "prod1.example.org".to_string()]);
        let names = host_names("other", &cfg);
        assert_eq!(names, vec!["other".to_string()]);
    }

    #[test]
    fn pick_cases() {
        let rules = vec![
            Rule { host: Some("prod*".to_string()), folder: None, colours: "production".to_string() },
            Rule { host: None, folder: Some("~/live".to_string()), colours: "live".to_string() },
        ];
        assert_eq!(pick(&rules, &["prod1.example.org".to_string()], None, "/home/u"), Some("production"));
        assert_eq!(pick(&rules, &[], Some("~/live"), "/home/u"), Some("live"));
        assert_eq!(pick(&rules, &[], Some("~/live/x"), "/home/u"), Some("live"));
        assert_eq!(pick(&rules, &[], Some("~/liver"), "/home/u"), None);
        assert_eq!(pick(&rules, &["other".to_string()], Some("~/live"), "/home/u"), None);
        let both = vec![Rule { host: Some("prod*".to_string()), folder: Some("~/live".to_string()), colours: "both".to_string() }];
        assert_eq!(pick(&both, &["prod1".to_string()], Some("~/other"), "/home/u"), Some("both"));
        assert_eq!(pick(&both, &[], Some("~/live"), "/home/u"), None);
    }
}
