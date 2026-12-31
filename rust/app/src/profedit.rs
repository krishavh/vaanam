use serde_json::{Map, Value};
use std::collections::HashSet;

use crate::profiles;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Draft {
    pub name: String,
    pub program: String,
    pub folder: String,
    pub colours: String,
    pub sky: String,
    pub font_size: String,
    pub env: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RuleDraft {
    pub on_host: bool,
    pub pattern: String,
    pub colours: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub field: &'static str,
    pub text: String,
}

fn problem(field: &'static str, text: impl Into<String>) -> Problem {
    Problem {
        field,
        text: text.into(),
    }
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn same_name(file: &str, name: &str) -> bool {
    file.trim() == name.trim()
}

fn is_var_name(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_reserved_var(name: &str) -> bool {
    name == "TERM"
        || name == "COLORTERM"
        || name == "TERM_PROGRAM"
        || name.starts_with("VAANAM")
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

fn find_profile_value<'a>(root: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    match root.get("profiles") {
        Some(Value::Array(items)) => items.iter().find(|item| {
            item.as_object()
                .and_then(|obj| obj.get("name"))
                .and_then(Value::as_str)
                .map(|n| same_name(n, name))
                == Some(true)
        }),
        Some(Value::Object(map)) => map
            .iter()
            .find(|(k, _)| same_name(k, name))
            .map(|(_, v)| v),
        _ => None,
    }
}

fn profile_obj_mut<'a>(
    root: &'a mut Map<String, Value>,
    name: &str,
) -> Option<&'a mut Map<String, Value>> {
    match root.get_mut("profiles") {
        Some(Value::Array(items)) => items.iter_mut().find_map(|item| {
            let obj = item.as_object_mut()?;
            if obj
                .get("name")
                .and_then(Value::as_str)
                .map(|n| same_name(n, name))
                == Some(true)
            {
                Some(obj)
            } else {
                None
            }
        }),
        Some(Value::Object(map)) => {
            let key = map.keys().find(|k| same_name(k, name)).cloned();
            key.and_then(|k| map.get_mut(&k)).and_then(Value::as_object_mut)
        }
        _ => None,
    }
}

fn profiles_container_problem(root: &Map<String, Value>) -> Option<Problem> {
    match root.get("profiles") {
        None | Some(Value::Null) | Some(Value::Array(_)) | Some(Value::Object(_)) => None,
        Some(_) => Some(problem(
            "file",
            "profiles in config.json is not a list. Correct it there first.",
        )),
    }
}

fn rules_array(root: &Map<String, Value>) -> Option<&Vec<Value>> {
    root.get("colour_rules").and_then(Value::as_array)
}

fn rules_array_mut(root: &mut Map<String, Value>) -> Option<&mut Vec<Value>> {
    root.get_mut("colour_rules").and_then(Value::as_array_mut)
}

fn rule_from_value(v: &Value) -> Option<RuleDraft> {
    let obj = v.as_object()?;
    let colours = obj.get("colours").and_then(Value::as_str)?.to_string();
    if colours.trim().is_empty() {
        return None;
    }
    if let Some(host) = obj.get("host").and_then(Value::as_str) {
        if !host.trim().is_empty() {
            return Some(RuleDraft {
                on_host: true,
                pattern: host.to_string(),
                colours,
            });
        }
    }
    let folder = obj.get("folder").and_then(Value::as_str)?;
    if folder.trim().is_empty() {
        return None;
    }
    Some(RuleDraft {
        on_host: false,
        pattern: folder.to_string(),
        colours,
    })
}

fn env_lines(env: &str) -> Vec<(usize, String)> {
    env.split('\n')
        .enumerate()
        .map(|(i, line)| (i + 1, line.to_string()))
        .collect()
}

fn parse_env_line(line: &str) -> Option<(String, String)> {
    let eq = line.find('=')?;
    let name = line[..eq].trim().to_string();
    let value = line[eq + 1..].to_string();
    Some((name, value))
}

fn env_map(env: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (_, line) in env_lines(env) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some((name, value)) = parse_env_line(&line) {
            out.push((name, value));
        }
    }
    out
}

fn old_env_object(root: &Map<String, Value>, name: &str) -> Option<Map<String, Value>> {
    let v = find_profile_value(root, name)?;
    let obj = v.as_object()?;
    obj.get("env").and_then(Value::as_object).cloned()
}

fn write_env(
    target: &mut Map<String, Value>,
    d: &Draft,
    old_env: Option<&Map<String, Value>>,
) {
    let mut new_env = Map::new();
    let form = env_map(&d.env);
    let mut form_by_name: Vec<(String, String)> = Vec::new();
    for (name, value) in &form {
        form_by_name.push((name.clone(), value.clone()));
    }

    for (name, value) in &form {
        let mut keep_old = false;
        if let Some(old) = old_env {
            if let Some(old_val) = old.get(name) {
                if !old_val.is_string() && value_text(old_val) == *value {
                    keep_old = true;
                }
            }
        }
        if keep_old {
            if let Some(old) = old_env {
                if let Some(old_val) = old.get(name) {
                    new_env.insert(name.clone(), old_val.clone());
                    continue;
                }
            }
        }
        new_env.insert(name.clone(), Value::String(value.clone()));
    }

    if let Some(old) = old_env {
        for (name, old_val) in old {
            if new_env.contains_key(name) {
                continue;
            }
            if has_control(&value_text(old_val)) {
                new_env.insert(name.clone(), old_val.clone());
            }
        }
    }

    if new_env.is_empty() {
        target.remove("env");
    } else {
        target.insert("env".to_string(), Value::Object(new_env));
    }
}

fn set_or_remove_string(target: &mut Map<String, Value>, key: &str, value: &str) {
    if value.is_empty() {
        target.remove(key);
    } else {
        target.insert(key.to_string(), Value::String(value.to_string()));
    }
}

fn set_or_remove_number(target: &mut Map<String, Value>, key: &str, value: Option<f64>) {
    match value {
        Some(v) => {
            if v.fract() == 0.0 {
                target.insert(key.to_string(), Value::Number((v as i64).into()));
            } else if let Some(n) = serde_json::Number::from_f64(v) {
                target.insert(key.to_string(), Value::Number(n));
            } else {
                target.remove(key);
            }
        }
        None => {
            target.remove(key);
        }
    }
}

fn parse_font_size(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    if t.is_empty() {
        return None;
    }
    let v = t.parse::<f64>().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(v)
}

fn profile_names(root: &Map<String, Value>) -> Vec<String> {
    profiles::parse_profiles(root.get("profiles"))
        .into_iter()
        .map(|p| p.name)
        .collect()
}

pub fn names(root: &Map<String, Value>) -> Vec<String> {
    profile_names(root)
}

pub fn draft_of(root: &Map<String, Value>, name: &str) -> Option<Draft> {
    let v = find_profile_value(root, name)?;
    let obj = v.as_object()?;
    let program = obj
        .get("command")
        .and_then(Value::as_str)
        .or_else(|| obj.get("shell").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let folder = obj
        .get("folder")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let colours = obj
        .get("colours")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let sky = obj
        .get("sky")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let font_size = match obj.get("font_size") {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    let mut env = String::new();
    if let Some(Value::Object(map)) = obj.get("env") {
        let mut first = true;
        for (k, v) in map {
            let text = value_text(v);
            if has_control(&text) {
                continue;
            }
            if !first {
                env.push('\n');
            }
            first = false;
            env.push_str(k);
            env.push('=');
            env.push_str(&text);
        }
    }
    Some(Draft {
        name: name.to_string(),
        program,
        folder,
        colours,
        sky,
        font_size,
        env,
    })
}

pub fn rules(root: &Map<String, Value>) -> Vec<(usize, RuleDraft)> {
    let mut out = Vec::new();
    if let Some(arr) = rules_array(root) {
        for (i, v) in arr.iter().enumerate() {
            if let Some(r) = rule_from_value(v) {
                out.push((i, r));
            }
        }
    }
    out
}

pub fn check(
    root: &Map<String, Value>,
    d: &Draft,
    old: Option<&str>,
    schemes: &[String],
    skies: &[String],
) -> Vec<Problem> {
    let mut out = Vec::new();
    if let Some(p) = profiles_container_problem(root) {
        out.push(p);
    }

    let name = d.name.trim();
    if name.is_empty() {
        out.push(problem("name", "A profile needs a name."));
    } else {
        if name.chars().count() > 40 || has_control(name) {
            out.push(problem("name", "At most 40 characters, on one line."));
        }
        let lower = name.to_lowercase();
        let duplicate = profile_names(root).iter().any(|n| {
            if let Some(old_name) = old {
                if n == old_name {
                    return false;
                }
            }
            n.to_lowercase() == lower
        });
        if duplicate {
            out.push(problem("name", "There is a profile with this name."));
        }
    }
    if old.is_none() && profile_names(root).len() >= 64 {
        out.push(problem("name", "At most 64 profiles."));
    }

    let program = d.program.trim();
    if has_control(program) {
        out.push(problem("program", "The program is one line."));
    }

    let folder = d.folder.trim();
    if !folder.is_empty()
        && folder != "~"
        && !folder.starts_with('/')
        && !folder.starts_with("~/")
    {
        out.push(problem("folder", "A folder starts with / or ~/."));
    }

    let colours = d.colours.trim();
    if !colours.is_empty() && !schemes.iter().any(|s| s == colours) {
        out.push(problem(
            "colours",
            format!("There are no colours with the name {}.", colours),
        ));
    }

    let sky = d.sky.trim();
    if !sky.is_empty() && !skies.iter().any(|s| s == sky) {
        out.push(problem(
            "sky",
            format!("There is no sky with the name {}.", sky),
        ));
    }

    let font_size = d.font_size.trim();
    if !font_size.is_empty() {
        match parse_font_size(font_size) {
            None => out.push(problem(
                "font_size",
                "A size is a number, for example 14.",
            )),
            Some(v) => {
                if v < 6.0 || v > 40.0 {
                    out.push(problem("font_size", "The size goes from 6 to 40."));
                }
            }
        }
    }

    let mut seen: HashSet<String> = HashSet::new();
    for (line_no, line) in env_lines(&d.env) {
        if line.trim().is_empty() {
            if has_control(&line) {
                out.push(problem(
                    "env",
                    format!("Line {}: the value holds a control character.", line_no),
                ));
            }
            continue;
        }
        if has_control(&line) {
            out.push(problem(
                "env",
                format!("Line {}: the value holds a control character.", line_no),
            ));
            continue;
        }
        let Some((name, _value)) = parse_env_line(&line) else {
            out.push(problem(
                "env",
                format!("Line {}: write NAME=value.", line_no),
            ));
            continue;
        };
        if !is_var_name(&name) {
            out.push(problem(
                "env",
                format!("Line {}: {} is no name for a variable.", line_no, name),
            ));
            continue;
        }
        if is_reserved_var(&name) {
            out.push(problem(
                "env",
                format!("Line {}: Vaanam sets {} itself.", line_no, name),
            ));
            continue;
        }
        if !seen.insert(name.clone()) {
            out.push(problem(
                "env",
                format!("Line {}: {} is there two times.", line_no, name),
            ));
        }
    }

    out
}

pub fn check_rule(
    root: &Map<String, Value>,
    r: &RuleDraft,
    old: Option<usize>,
    schemes: &[String],
) -> Vec<Problem> {
    let mut out = Vec::new();
    let pattern = r.pattern.trim();

    if pattern.is_empty() {
        if r.on_host {
            out.push(problem("pattern", "Write a host, for example prod*."));
        } else {
            out.push(problem("pattern", "Write a folder, for example ~/live."));
        }
    } else if has_control(pattern) {
        out.push(problem("pattern", "The pattern is one line."));
    } else if r.on_host {
        if pattern.contains(' ') || pattern.contains('/') {
            out.push(problem("pattern", "A host has no space and no /."));
        }
    } else if pattern != "~" && !pattern.starts_with('/') && !pattern.starts_with("~/") {
        out.push(problem("pattern", "A folder starts with / or ~/."));
    }

    let colours = r.colours.trim();
    if colours.is_empty() {
        out.push(problem("colours", "Choose the colours."));
    } else if !schemes.iter().any(|s| s == colours) {
        out.push(problem(
            "colours",
            format!("There are no colours with the name {}.", colours),
        ));
    }

    if !pattern.is_empty() && !has_control(pattern) {
        let duplicate = rules(root).iter().any(|(idx, other)| {
            if let Some(old_idx) = old {
                if *idx == old_idx {
                    return false;
                }
            }
            other.on_host == r.on_host && other.pattern == pattern
        });
        if duplicate {
            out.push(problem(
                "pattern",
                format!("There is a rule for {}.", pattern),
            ));
        }
    }

    if old.is_none() && rules(root).len() >= 200 {
        out.push(problem("pattern", "At most 200 rules."));
    }

    out
}

pub fn secrets(env: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (_, line) in env_lines(env) {
        if line.trim().is_empty() {
            continue;
        }
        let Some((name, value)) = parse_env_line(&line) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let upper = name.to_ascii_uppercase();
        let by_name = !value.is_empty()
            && !value.starts_with('/')
            && !value.starts_with('~')
            && (upper.contains("TOKEN")
                || upper.contains("SECRET")
                || upper.contains("PASSWORD")
                || upper.contains("PASSWD")
                || upper.contains("PASSPHRASE")
                || upper.contains("API_KEY")
                || upper.contains("APIKEY")
                || upper.contains("ACCESS_KEY")
                || upper.contains("PRIVATE_KEY")
                || upper.contains("CREDENTIAL")
                || upper.ends_with("_KEY")
                || upper.ends_with("_PW")
                || upper.ends_with("_PASS")
                || upper == "PASS");

        let by_value = value.starts_with("sk-")
            || value.starts_with("ghp_")
            || value.starts_with("gho_")
            || value.starts_with("github_pat_")
            || value.starts_with("glpat-")
            || value.starts_with("xoxb-")
            || value.starts_with("xoxp-")
            || value.starts_with("AKIA")
            || value.starts_with("hf_")
            || value.starts_with("-----BEGIN")
            || value.starts_with("eyJ")
            || {
                let chars: Vec<char> = value.chars().collect();
                let long = chars.len() >= 24;
                let no_space = !value.contains(' ');
                let no_slash = !value.contains('/');
                let no_dot = !value.contains('.');
                let has_upper = chars.iter().any(|c| c.is_ascii_uppercase());
                let has_lower = chars.iter().any(|c| c.is_ascii_lowercase());
                let has_digit = chars.iter().any(|c| c.is_ascii_digit());
                long && no_space && no_slash && no_dot && has_upper && has_lower && has_digit
            };

        if (by_name || by_value) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub fn save(
    root: &mut Map<String, Value>,
    d: &Draft,
    old: Option<&str>,
    schemes: &[String],
    skies: &[String],
) -> Result<(), Vec<Problem>> {
    let problems = check(root, d, old, schemes, skies);
    if !problems.is_empty() {
        return Err(problems);
    }

    if let Some(old_name) = old {
        if find_profile_value(root, old_name).is_none() {
            return Err(vec![problem(
                "file",
                format!(
                    "The profile {} is not in the file any more.",
                    old_name.trim()
                ),
            )]);
        }
    }

    let name = d.name.trim().to_string();
    let program = d.program.trim().to_string();
    let folder = d.folder.trim().to_string();
    let colours = d.colours.trim().to_string();
    let sky = d.sky.trim().to_string();
    let font_size = parse_font_size(d.font_size.trim());

    let old_env = old.and_then(|n| old_env_object(root, n));

    let mut obj = Map::new();
    if let Some(old_name) = old {
        if let Some(existing) = profile_obj_mut(root, old_name) {
            obj = existing.clone();
        }
    }

    let is_object_form = matches!(root.get("profiles"), Some(Value::Object(_)));
    if !is_object_form || obj.contains_key("name") {
        obj.insert("name".to_string(), Value::String(name.clone()));
    }
    set_or_remove_string(&mut obj, "folder", &folder);
    set_or_remove_string(&mut obj, "colours", &colours);
    set_or_remove_string(&mut obj, "sky", &sky);
    set_or_remove_number(&mut obj, "font_size", font_size);

    let had_shell = obj.get("shell").is_some();
    let had_command = obj.get("command").is_some();
    if had_shell && had_command {
        set_or_remove_string(&mut obj, "command", &program);
    } else if program.is_empty() {
        obj.remove("shell");
        obj.remove("command");
    } else if program.contains(' ') || !program.starts_with('/') {
        set_or_remove_string(&mut obj, "command", &program);
        obj.remove("shell");
    } else {
        set_or_remove_string(&mut obj, "shell", &program);
        obj.remove("command");
    }

    write_env(&mut obj, d, old_env.as_ref());

    if let Some(old_name) = old {
        if !same_name(old_name, &name) {
            if let Some(Value::Object(map)) = root.get_mut("profiles") {
                let key = map.keys().find(|k| same_name(k, old_name)).cloned();
                if let Some(k) = key {
                    if let Some(v) = map.remove(&k) {
                        map.insert(name.clone(), v);
                    }
                }
            } else if let Some(Value::Array(items)) = root.get_mut("profiles") {
                for item in items.iter_mut() {
                    if let Some(o) = item.as_object_mut() {
                        if o.get("name")
                            .and_then(Value::as_str)
                            .map(|n| same_name(n, old_name))
                            == Some(true)
                        {
                            o.insert("name".to_string(), Value::String(name.clone()));
                            break;
                        }
                    }
                }
            }
            if let Some(Value::Object(keys)) = root.get_mut("keys") {
                let old_key = format!("profile:{}", old_name.trim());
                let new_key = format!("profile:{}", name);
                if let Some(v) = keys.remove(&old_key) {
                    keys.insert(new_key, v);
                }
            }
        }
        if let Some(existing) = profile_obj_mut(root, &name) {
            *existing = obj;
        }
    } else {
        match root.get_mut("profiles") {
            Some(Value::Array(items)) => {
                items.push(Value::Object(obj));
            }
            Some(Value::Object(map)) => {
                map.insert(name.clone(), Value::Object(obj));
            }
            _ => {
                let mut items = Vec::new();
                items.push(Value::Object(obj));
                root.insert("profiles".to_string(), Value::Array(items));
            }
        }
    }

    Ok(())
}

pub fn delete(root: &mut Map<String, Value>, name: &str) -> bool {
    let mut removed = false;
    match root.get_mut("profiles") {
        Some(Value::Array(items)) => {
            let before = items.len();
            items.retain(|item| {
                item.as_object()
                    .and_then(|o| o.get("name"))
                    .and_then(Value::as_str)
                    .map(|n| same_name(n, name))
                    != Some(true)
            });
            removed = items.len() != before;
            if items.is_empty() {
                root.remove("profiles");
            }
        }
        Some(Value::Object(map)) => {
            let key = map.keys().find(|k| same_name(k, name)).cloned();
            if let Some(k) = key {
                removed = map.remove(&k).is_some();
            }
            if map.is_empty() {
                root.remove("profiles");
            }
        }
        _ => {}
    }
    if removed {
        if let Some(Value::Object(keys)) = root.get_mut("keys") {
            keys.remove(&format!("profile:{}", name.trim()));
            if keys.is_empty() {
                root.remove("keys");
            }
        }
    }
    removed
}

pub fn save_rule(
    root: &mut Map<String, Value>,
    r: &RuleDraft,
    old: Option<usize>,
    schemes: &[String],
) -> Result<(), Vec<Problem>> {
    if let Some(idx) = old {
        let shown = rules(root);
        if !shown.iter().any(|(i, _)| *i == idx) {
            return Err(vec![problem(
                "file",
                "The rule is not in the file any more.",
            )]);
        }
    }

    let problems = check_rule(root, r, old, schemes);
    if !problems.is_empty() {
        return Err(problems);
    }

    let pattern = r.pattern.trim().to_string();
    let colours = r.colours.trim().to_string();

    let mut obj = Map::new();
    if let Some(idx) = old {
        if let Some(arr) = rules_array(root) {
            if let Some(Value::Object(existing)) = arr.get(idx) {
                obj = existing.clone();
            }
        }
    }

    let was_host = old
        .and_then(|i| rules_array(root).and_then(|a| a.get(i)))
        .and_then(Value::as_object)
        .map(|o| o.get("host").is_some())
        .unwrap_or(false);

    if r.on_host {
        obj.insert("host".to_string(), Value::String(pattern));
        if !was_host {
            obj.remove("folder");
        }
    } else {
        obj.insert("folder".to_string(), Value::String(pattern));
        if was_host {
            obj.remove("host");
        }
    }
    obj.insert("colours".to_string(), Value::String(colours));

    match root.get_mut("colour_rules") {
        Some(Value::Array(items)) => {
            if let Some(idx) = old {
                if idx < items.len() {
                    items[idx] = Value::Object(obj);
                } else {
                    items.push(Value::Object(obj));
                }
            } else {
                items.push(Value::Object(obj));
            }
        }
        Some(Value::Null) | None => {
            root.insert(
                "colour_rules".to_string(),
                Value::Array(vec![Value::Object(obj)]),
            );
        }
        Some(_) => {
            return Err(vec![problem(
                "file",
                "colour_rules in config.json is not a list. Correct it there first.",
            )]);
        }
    }

    Ok(())
}

pub fn delete_rule(root: &mut Map<String, Value>, index: usize) -> bool {
    let Some(arr) = rules_array_mut(root) else {
        return false;
    };
    if index >= arr.len() {
        return false;
    }
    arr.remove(index);
    if arr.is_empty() {
        root.remove("colour_rules");
    }
    true
}

pub fn move_rule(root: &mut Map<String, Value>, index: usize, up: bool) -> Option<usize> {
    let shown = rules(root);
    let pos = shown.iter().position(|(i, _)| *i == index)?;
    let target_pos = if up {
        if pos == 0 {
            return None;
        }
        pos - 1
    } else {
        if pos + 1 >= shown.len() {
            return None;
        }
        pos + 1
    };
    let target_index = shown.get(target_pos)?.0;
    let arr = rules_array_mut(root)?;
    if index >= arr.len() || target_index >= arr.len() {
        return None;
    }
    arr.swap(index, target_index);
    Some(target_index)
}

pub fn free_name(root: &Map<String, Value>, base: &str) -> String {
    let existing: HashSet<String> = profile_names(root)
        .into_iter()
        .map(|n| n.to_lowercase())
        .collect();
    if !existing.contains(&base.to_lowercase()) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{} {}", base, n);
        if !existing.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

#[derive(Default)]
pub struct Back {
    profiles: Option<Value>,
    colour_rules: Option<Value>,
    keys: Option<Value>,
    armed: bool,
}

impl Back {
    pub fn keep(&mut self, root: &Map<String, Value>) {
        self.profiles = root.get("profiles").cloned();
        self.colour_rules = root.get("colour_rules").cloned();
        self.keys = root.get("keys").cloned();
        self.armed = true;
    }

    pub fn back(&mut self, root: &mut Map<String, Value>) -> bool {
        if !self.armed {
            return false;
        }
        match &self.profiles {
            Some(v) => {
                root.insert("profiles".to_string(), v.clone());
            }
            None => {
                root.remove("profiles");
            }
        }
        match &self.colour_rules {
            Some(v) => {
                root.insert("colour_rules".to_string(), v.clone());
            }
            None => {
                root.remove("colour_rules");
            }
        }
        match &self.keys {
            Some(v) => {
                root.insert("keys".to_string(), v.clone());
            }
            None => {
                root.remove("keys");
            }
        }
        self.profiles = None;
        self.colour_rules = None;
        self.keys = None;
        self.armed = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn root_with_profiles(v: Value) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("profiles".to_string(), v);
        m
    }

    #[test]
    fn names_use_reader_order() {
        let root = root_with_profiles(json!([
            {"name": "b"},
            {"name": "a"},
            {"x": 1}
        ]));
        assert_eq!(names(&root), vec!["b".to_string(), "a".to_string()]);
    }

    #[test]
    fn draft_of_prefers_command() {
        let root = root_with_profiles(json!([
            {"name": "p", "shell": "/bin/sh", "command": "echo hi"}
        ]));
        let d = draft_of(&root, "p").unwrap();
        assert_eq!(d.program, "echo hi");
    }

    #[test]
    fn draft_of_reads_object_form() {
        let root = root_with_profiles(json!({
            "p": {"folder": "~/x", "colours": "dark"}
        }));
        let d = draft_of(&root, "p").unwrap();
        assert_eq!(d.folder, "~/x");
        assert_eq!(d.colours, "dark");
    }

    #[test]
    fn rules_skip_bad_entries_and_keep_index() {
        let mut root = Map::new();
        root.insert(
            "colour_rules".to_string(),
            json!([
                {"host": "a", "colours": "c"},
                {"x": 1},
                {"folder": "~/x", "colours": "d"}
            ]),
        );
        let r = rules(&root);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, 0);
        assert_eq!(r[1].0, 2);
    }

    #[test]
    fn check_name_empty() {
        let root = Map::new();
        let d = Draft { name: "  ".to_string(), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.field == "name" && x.text == "A profile needs a name."));
    }

    #[test]
    fn check_name_too_long() {
        let root = Map::new();
        let d = Draft { name: "a".repeat(41), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "At most 40 characters, on one line."));
    }

    #[test]
    fn check_name_duplicate_case_insensitive() {
        let root = root_with_profiles(json!([{"name": "Work"}]));
        let d = Draft { name: "work".to_string(), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "There is a profile with this name."));
    }

    #[test]
    fn check_folder_rule() {
        let root = Map::new();
        let d = Draft { name: "p".to_string(), folder: "rel".to_string(), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "A folder starts with / or ~/."));
    }

    #[test]
    fn check_colours_and_sky() {
        let root = Map::new();
        let d = Draft {
            name: "p".to_string(),
            colours: "nope".to_string(),
            sky: "none".to_string(),
            ..Default::default()
        };
        let p = check(&root, &d, None, &["dark".to_string()], &["blue".to_string()]);
        assert!(p.iter().any(|x| x.text == "There are no colours with the name nope."));
        assert!(p.iter().any(|x| x.text == "There is no sky with the name none."));
    }

    #[test]
    fn check_font_size_comma() {
        let root = Map::new();
        let d = Draft { name: "p".to_string(), font_size: "13,5".to_string(), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.is_empty());
    }

    #[test]
    fn check_font_size_range() {
        let root = Map::new();
        let d = Draft { name: "p".to_string(), font_size: "5".to_string(), ..Default::default() };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "The size goes from 6 to 40."));
    }

    #[test]
    fn check_env_errors() {
        let root = Map::new();
        let d = Draft {
            name: "p".to_string(),
            env: "A=1\nBAD\n1X=2\nTERM=x\nA=3".to_string(),
            ..Default::default()
        };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "Line 2: write NAME=value."));
        assert!(p.iter().any(|x| x.text == "Line 3: 1X is no name for a variable."));
        assert!(p.iter().any(|x| x.text == "Line 4: Vaanam sets TERM itself."));
        assert!(p.iter().any(|x| x.text == "Line 5: A is there two times."));
    }

    #[test]
    fn check_env_control_character() {
        let root = Map::new();
        let d = Draft {
            name: "p".to_string(),
            env: "A=1\t2".to_string(),
            ..Default::default()
        };
        let p = check(&root, &d, None, &[], &[]);
        assert!(p.iter().any(|x| x.text == "Line 1: the value holds a control character."));
    }

    #[test]
    fn check_rule_empty_pattern() {
        let root = Map::new();
        let r = RuleDraft { on_host: true, pattern: "".to_string(), colours: "c".to_string() };
        let p = check_rule(&root, &r, None, &["c".to_string()]);
        assert!(p.iter().any(|x| x.text == "Write a host, for example prod*."));
    }

    #[test]
    fn check_rule_host_space() {
        let root = Map::new();
        let r = RuleDraft { on_host: true, pattern: "a b".to_string(), colours: "c".to_string() };
        let p = check_rule(&root, &r, None, &["c".to_string()]);
        assert!(p.iter().any(|x| x.text == "A host has no space and no /."));
    }

    #[test]
    fn check_rule_duplicate() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"host": "a", "colours": "c"}]));
        let r = RuleDraft { on_host: true, pattern: "a".to_string(), colours: "c".to_string() };
        let p = check_rule(&root, &r, None, &["c".to_string()]);
        assert!(p.iter().any(|x| x.text == "There is a rule for a."));
    }

    #[test]
    fn secrets_finds_token_and_ignores_editor() {
        let s = secrets("GITHUB_TOKEN=abc\nEDITOR=vim\nPATH_KEY=/home/x/key");
        assert_eq!(s, vec!["GITHUB_TOKEN".to_string()]);
    }

    #[test]
    fn secrets_finds_by_value() {
        let s = secrets("A=sk-123\nB=eyJabc");
        assert_eq!(s, vec!["A".to_string(), "B".to_string()]);
    }

    #[test]
    fn save_adds_profile_and_keeps_unknown_keys() {
        let mut root = Map::new();
        root.insert("other".to_string(), json!(1));
        let d = Draft {
            name: "p".to_string(),
            program: "/bin/zsh".to_string(),
            folder: "~/x".to_string(),
            colours: "dark".to_string(),
            sky: "blue".to_string(),
            font_size: "13,5".to_string(),
            env: "A=1=2\nB=hello world".to_string(),
        };
        save(&mut root, &d, None, &["dark".to_string()], &["blue".to_string()]).unwrap();
        assert_eq!(root.get("other"), Some(&json!(1)));
        let arr = root.get("profiles").and_then(Value::as_array).unwrap();
        assert_eq!(arr.len(), 1);
        let obj = arr[0].as_object().unwrap();
        assert_eq!(obj.get("shell"), Some(&json!("/bin/zsh")));
        assert_eq!(obj.get("font_size"), Some(&json!(13.5)));
        assert_eq!(obj.get("env"), Some(&json!({"A": "1=2", "B": "hello world"})));
    }

    #[test]
    fn save_keeps_unknown_profile_fields() {
        let mut root = root_with_profiles(json!([
            {"name": "p", "extra": 7, "folder": "~/a"}
        ]));
        let d = Draft { name: "p".to_string(), folder: "~/b".to_string(), ..Default::default() };
        save(&mut root, &d, Some("p"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("extra"), Some(&json!(7)));
        assert_eq!(obj.get("folder"), Some(&json!("~/b")));
    }

    #[test]
    fn save_rename_moves_key() {
        let mut root = root_with_profiles(json!([{"name": "old"}]));
        root.insert("keys".to_string(), json!({"profile:old": "Ctrl+1"}));
        let d = Draft { name: "new".to_string(), ..Default::default() };
        save(&mut root, &d, Some("old"), &[], &[]).unwrap();
        let keys = root.get("keys").and_then(Value::as_object).unwrap();
        assert_eq!(keys.get("profile:new"), Some(&json!("Ctrl+1")));
        assert!(keys.get("profile:old").is_none());
    }

    #[test]
    fn save_object_form_stays_object() {
        let mut root = root_with_profiles(json!({"p": {"folder": "~/a"}}));
        let d = Draft { name: "q".to_string(), ..Default::default() };
        save(&mut root, &d, None, &[], &[]).unwrap();
        assert!(root.get("profiles").and_then(Value::as_object).is_some());
    }

    #[test]
    fn save_wrong_profiles_type_changes_nothing() {
        let mut root = root_with_profiles(json!("bad"));
        let before = root.clone();
        let d = Draft { name: "p".to_string(), ..Default::default() };
        let err = save(&mut root, &d, None, &[], &[]).unwrap_err();
        assert!(err.iter().any(|p| p.field == "file"));
        assert_eq!(root, before);
    }

    #[test]
    fn save_reads_back_with_parse_profiles() {
        let mut root = Map::new();
        let d = Draft {
            name: "p".to_string(),
            program: "echo hi".to_string(),
            folder: "~/x".to_string(),
            colours: "dark".to_string(),
            sky: "blue".to_string(),
            font_size: "14".to_string(),
            env: "A=1".to_string(),
        };
        save(&mut root, &d, None, &["dark".to_string()], &["blue".to_string()]).unwrap();
        let parsed = profiles::parse_profiles(root.get("profiles"));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "p");
        assert_eq!(parsed[0].command.as_deref(), Some("echo hi"));
        assert_eq!(parsed[0].folder.as_deref(), Some("~/x"));
        assert_eq!(parsed[0].font_size, Some(14.0));
    }

    #[test]
    fn delete_removes_profile_and_key() {
        let mut root = root_with_profiles(json!([{"name": "p"}]));
        root.insert("keys".to_string(), json!({"profile:p": "x"}));
        assert!(delete(&mut root, "p"));
        assert!(root.get("profiles").is_none());
        assert!(root.get("keys").is_none());
    }

    #[test]
    fn save_rule_keeps_unknown_fields() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"host": "a", "colours": "c", "extra": 1}]));
        let r = RuleDraft { on_host: true, pattern: "b".to_string(), colours: "c".to_string() };
        save_rule(&mut root, &r, Some(0), &["c".to_string()]).unwrap();
        let obj = root.get("colour_rules").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("extra"), Some(&json!(1)));
        assert_eq!(obj.get("host"), Some(&json!("b")));
    }

    #[test]
    fn move_rule_swaps_shown_neighbors() {
        let mut root = Map::new();
        root.insert(
            "colour_rules".to_string(),
            json!([
                {"host": "a", "colours": "c"},
                {"bad": true},
                {"host": "b", "colours": "c"}
            ]),
        );
        let new_idx = move_rule(&mut root, 2, true).unwrap();
        assert_eq!(new_idx, 0);
        let arr = root.get("colour_rules").and_then(Value::as_array).unwrap();
        assert_eq!(arr[0].get("host"), Some(&json!("b")));
    }

    #[test]
    fn free_name_counts_up() {
        let root = root_with_profiles(json!([{"name": "New profile"}, {"name": "New profile 2"}]));
        assert_eq!(free_name(&root, "New profile"), "New profile 3");
    }

    #[test]
    fn back_restores_exact_root() {
        let mut root = root_with_profiles(json!([{"name": "p"}]));
        root.insert("other".to_string(), json!(1));
        let before = root.clone();
        let mut back = Back::default();
        back.keep(&root);
        delete(&mut root, "p");
        assert!(back.back(&mut root));
        assert_eq!(root, before);
        assert!(!back.back(&mut root));
    }

    #[test]
    fn env_non_string_old_value_stays_when_text_same() {
        let mut root = root_with_profiles(json!([
            {"name": "p", "env": {"A": 5, "B": "x"}}
        ]));
        let d = Draft { name: "p".to_string(), env: "A=5\nB=y".to_string(), ..Default::default() };
        save(&mut root, &d, Some("p"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        let env = obj.get("env").and_then(Value::as_object).unwrap();
        assert_eq!(env.get("A"), Some(&json!(5)));
        assert_eq!(env.get("B"), Some(&json!("y")));
    }

    #[test]
    fn draft_of_skips_control_char_env() {
        let root = root_with_profiles(json!([
            {"name": "p", "env": {"A": "one\ntwo", "B": "ok"}}
        ]));
        let d = draft_of(&root, "p").unwrap();
        assert_eq!(d.env, "B=ok");
    }

    #[test]
    fn save_keeps_control_char_env_unchanged() {
        let mut root = root_with_profiles(json!([
            {"name": "p", "env": {"A": "one\ntwo", "B": "ok"}}
        ]));
        let d = Draft { name: "p".to_string(), env: "B=new".to_string(), ..Default::default() };
        save(&mut root, &d, Some("p"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        let env = obj.get("env").and_then(Value::as_object).unwrap();
        assert_eq!(env.get("A"), Some(&json!("one\ntwo")));
        assert_eq!(env.get("B"), Some(&json!("new")));
    }

    #[test]
    fn save_control_char_env_replaced_when_form_has_name() {
        let mut root = root_with_profiles(json!([
            {"name": "p", "env": {"A": "one\ntwo"}}
        ]));
        let d = Draft { name: "p".to_string(), env: "A=fixed".to_string(), ..Default::default() };
        save(&mut root, &d, Some("p"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        let env = obj.get("env").and_then(Value::as_object).unwrap();
        assert_eq!(env.get("A"), Some(&json!("fixed")));
    }

    #[test]
    fn save_missing_old_profile_errors() {
        let mut root = root_with_profiles(json!([{"name": "other"}]));
        let before = root.clone();
        let d = Draft { name: "Work".to_string(), ..Default::default() };
        let err = save(&mut root, &d, Some("Work"), &[], &[]).unwrap_err();
        assert!(err.iter().any(|p| p.field == "file" && p.text == "The profile Work is not in the file any more."));
        assert_eq!(root, before);
    }

    #[test]
    fn save_trimmed_name_matches_entry() {
        let mut root = root_with_profiles(json!([{"name": " Work "}]));
        let d = Draft { name: "Work".to_string(), folder: "~/x".to_string(), ..Default::default() };
        save(&mut root, &d, Some("Work"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("name"), Some(&json!("Work")));
        assert_eq!(obj.get("folder"), Some(&json!("~/x")));
    }

    #[test]
    fn save_object_form_no_name_field() {
        let mut root = root_with_profiles(json!({"Work": {"folder": "~/a"}}));
        let d = Draft { name: "Work".to_string(), folder: "~/b".to_string(), ..Default::default() };
        save(&mut root, &d, Some("Work"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_object).and_then(|m| m.get("Work")).and_then(Value::as_object).unwrap();
        assert!(obj.get("name").is_none());
        assert_eq!(obj.get("folder"), Some(&json!("~/b")));
    }

    #[test]
    fn save_object_form_keeps_existing_name_field() {
        let mut root = root_with_profiles(json!({"Work": {"name": "Work", "folder": "~/a"}}));
        let d = Draft { name: "Work".to_string(), folder: "~/b".to_string(), ..Default::default() };
        save(&mut root, &d, Some("Work"), &[], &[]).unwrap();
        let obj = root.get("profiles").and_then(Value::as_object).and_then(|m| m.get("Work")).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("name"), Some(&json!("Work")));
    }

    #[test]
    fn save_rule_missing_index_errors() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"host": "a", "colours": "c"}]));
        let before = root.clone();
        let r = RuleDraft { on_host: true, pattern: "b".to_string(), colours: "c".to_string() };
        let err = save_rule(&mut root, &r, Some(5), &["c".to_string()]).unwrap_err();
        assert!(err.iter().any(|p| p.field == "file" && p.text == "The rule is not in the file any more."));
        assert_eq!(root, before);
    }

    #[test]
    fn save_rule_not_shown_index_errors() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"x": 1}, {"host": "a", "colours": "c"}]));
        let before = root.clone();
        let r = RuleDraft { on_host: true, pattern: "b".to_string(), colours: "c".to_string() };
        let err = save_rule(&mut root, &r, Some(0), &["c".to_string()]).unwrap_err();
        assert!(err.iter().any(|p| p.field == "file" && p.text == "The rule is not in the file any more."));
        assert_eq!(root, before);
    }

    #[test]
    fn save_rule_keeps_other_field_when_kind_same() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"host": "a", "folder": "~/x", "colours": "c"}]));
        let r = RuleDraft { on_host: true, pattern: "b".to_string(), colours: "c".to_string() };
        save_rule(&mut root, &r, Some(0), &["c".to_string()]).unwrap();
        let obj = root.get("colour_rules").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("host"), Some(&json!("b")));
        assert_eq!(obj.get("folder"), Some(&json!("~/x")));
    }

    #[test]
    fn save_rule_removes_other_field_when_kind_changes() {
        let mut root = Map::new();
        root.insert("colour_rules".to_string(), json!([{"folder": "~/x", "colours": "c"}]));
        let r = RuleDraft { on_host: true, pattern: "b".to_string(), colours: "c".to_string() };
        save_rule(&mut root, &r, Some(0), &["c".to_string()]).unwrap();
        let obj = root.get("colour_rules").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_object).unwrap();
        assert_eq!(obj.get("host"), Some(&json!("b")));
        assert!(obj.get("folder").is_none());
    }

    #[test]
    fn rules_skip_empty_host_and_colours() {
        let mut root = Map::new();
        root.insert(
            "colour_rules".to_string(),
            json!([
                {"host": "", "colours": "c"},
                {"host": "a", "colours": ""},
                {"host": "b", "colours": "c"}
            ]),
        );
        let r = rules(&root);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, 2);
    }

    #[test]
    fn delete_trimmed_name_matches_entry() {
        let mut root = root_with_profiles(json!([{"name": " Work "}]));
        assert!(delete(&mut root, "Work"));
        assert!(root.get("profiles").is_none());
    }
}
