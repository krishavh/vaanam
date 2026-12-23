//! Snippets with blanks: parse, search, fill. Pure logic, no GTK.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Snippet {
    pub name: String,
    pub text: String,
    pub note: String,
    pub tags: Vec<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Blank {
    pub name: String,
    pub default: Option<String>,
}

#[allow(dead_code)]
pub fn parse(json_text: &str) -> Vec<Snippet> {
    let value: serde_json::Value = match serde_json::from_str(json_text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let arr = match value.as_array() {
        Some(a) => a,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in arr {
        if out.len() >= 500 {
            break;
        }
        let obj = match item.as_object() {
            Some(o) => o,
            None => continue,
        };
        let name = match obj.get("name").and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        let text = match obj.get("text").and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        let key = name.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        let note = obj
            .get("note")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let tags = obj
            .get("tags")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let text: String = text.chars().take(4000).collect();
        out.push(Snippet {
            name: name.to_string(),
            text,
            note,
            tags,
        });
    }
    out
}

#[derive(Serialize)]
struct JsonSnippet<'a> {
    name: &'a str,
    text: &'a str,
    note: &'a str,
    tags: &'a [String],
}

#[allow(dead_code)]
pub fn to_json(list: &[Snippet]) -> String {
    let arr: Vec<JsonSnippet> = list
        .iter()
        .map(|s| JsonSnippet {
            name: &s.name,
            text: &s.text,
            note: &s.note,
            tags: &s.tags,
        })
        .collect();
    match serde_json::to_string_pretty(&arr) {
        Ok(mut s) => {
            s.push('\n');
            s
        }
        Err(_) => "[]\n".to_string(),
    }
}

#[derive(Debug, Clone)]
enum Token {
    Literal(String),
    Blank { name: String, default: Option<String> },
}

fn parse_blank_at(text: &str, start: usize) -> Option<(String, Option<String>, usize)> {
    let mut i = start + 1;
    let first = text[i..].chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let name_start = i;
    i += first.len_utf8();
    while let Some(c) = text[i..].chars().next() {
        if c.is_ascii_alphanumeric() || c == '_' {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    let name = &text[name_start..i];
    let next = text[i..].chars().next()?;
    if next == '}' {
        return Some((name.to_string(), None, i + 1));
    }
    if next == ':' {
        let def_start = i + 1;
        let mut j = def_start;
        while let Some(c) = text[j..].chars().next() {
            if c == '}' {
                let default = &text[def_start..j];
                return Some((name.to_string(), Some(default.to_string()), j + 1));
            }
            j += c.len_utf8();
        }
        return None;
    }
    None
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut lit = String::new();
    let mut i = 0;
    let mut prev: Option<char> = None;
    while i < text.len() {
        let c = match text[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        if c == '{' {
            let next_i = i + 1;
            if let Some(next_c) = text[next_i..].chars().next() {
                if next_c == '{' {
                    lit.push('{');
                    i += 2;
                    prev = Some('{');
                    continue;
                }
            }
            if prev == Some('$') {
                lit.push('{');
                i += 1;
                prev = Some('{');
                continue;
            }
            if let Some((name, default, end_i)) = parse_blank_at(text, i) {
                if !lit.is_empty() {
                    tokens.push(Token::Literal(std::mem::take(&mut lit)));
                }
                tokens.push(Token::Blank { name, default });
                i = end_i;
                prev = Some('}');
                continue;
            }
            lit.push('{');
            i += 1;
            prev = Some('{');
        } else if c == '}' {
            let next_i = i + 1;
            if let Some(next_c) = text[next_i..].chars().next() {
                if next_c == '}' {
                    lit.push('}');
                    i += 2;
                    prev = Some('}');
                    continue;
                }
            }
            lit.push('}');
            i += 1;
            prev = Some('}');
        } else {
            lit.push(c);
            i += c.len_utf8();
            prev = Some(c);
        }
    }
    if !lit.is_empty() {
        tokens.push(Token::Literal(lit));
    }
    tokens
}

/// The line to put on the prompt: a blank becomes its default value or nothing, `{{` becomes `{`.
/// Also the names of the blanks, each once, for the message that asks for them.
pub fn open_line(text: &str) -> (String, Vec<String>) {
    let mut line = String::new();
    let mut names: Vec<String> = Vec::new();
    for tok in tokenize(text) {
        match tok {
            Token::Literal(l) => line.push_str(&l),
            Token::Blank { name, default } => {
                line.push_str(default.as_deref().unwrap_or(""));
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    (line, names)
}

#[allow(dead_code)]
pub fn blanks(text: &str) -> Vec<Blank> {
    let tokens = tokenize(text);
    let mut order: Vec<String> = Vec::new();
    let mut defaults: HashMap<String, Option<String>> = HashMap::new();
    for tok in &tokens {
        if let Token::Blank { name, default } = tok {
            if !defaults.contains_key(name) {
                order.push(name.clone());
                defaults.insert(name.clone(), default.clone());
            } else if let Some(entry) = defaults.get_mut(name) {
                if entry.is_none() && default.is_some() {
                    *entry = default.clone();
                }
            }
        }
    }
    order
        .into_iter()
        .map(|name| {
            let default = defaults.get(&name).cloned().flatten();
            Blank { name, default }
        })
        .collect()
}

fn quote_value(v: &str) -> String {
    if v.is_empty() {
        return "''".to_string();
    }
    let safe = v.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '_' | '.' | '/' | ':' | '@' | '%' | '+' | '=' | ',' | '-')
    });
    if safe {
        v.to_string()
    } else {
        let mut out = String::with_capacity(v.len() + 2);
        out.push('\'');
        for c in v.chars() {
            if c == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(c);
            }
        }
        out.push('\'');
        out
    }
}

#[allow(dead_code)]
pub fn fill(text: &str, values: &[(&str, &str)]) -> Result<String, String> {
    let tokens = tokenize(text);
    let mut defaults: HashMap<String, Option<String>> = HashMap::new();
    for tok in &tokens {
        if let Token::Blank { name, default } = tok {
            if !defaults.contains_key(name) {
                defaults.insert(name.clone(), default.clone());
            } else if let Some(entry) = defaults.get_mut(name) {
                if entry.is_none() && default.is_some() {
                    *entry = default.clone();
                }
            }
        }
    }
    let mut out = String::new();
    for tok in tokens {
        match tok {
            Token::Literal(s) => out.push_str(&s),
            Token::Blank { name, .. } => {
                let val = values
                    .iter()
                    .find(|(k, _)| *k == name.as_str())
                    .map(|(_, v)| *v);
                let val = match val {
                    Some(v) => v.to_string(),
                    None => match defaults.get(&name).and_then(|d| d.clone()) {
                        Some(d) => d,
                        None => return Err(format!("no value for {}", name)),
                    },
                };
                out.push_str(&quote_value(&val));
            }
        }
    }
    Ok(out)
}

#[allow(dead_code)]
pub fn search<'a>(list: &'a [Snippet], query: &str, limit: usize) -> Vec<&'a Snippet> {
    if limit == 0 {
        return Vec::new();
    }
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return list.iter().take(limit).collect();
    }
    let mut hits: Vec<(&Snippet, bool)> = Vec::new();
    for s in list {
        let name_l = s.name.to_lowercase();
        let note_l = s.note.to_lowercase();
        let text_l = s.text.to_lowercase();
        let tags_l: Vec<String> = s.tags.iter().map(|t| t.to_lowercase()).collect();
        let mut all_found = true;
        let mut name_hit = false;
        for w in &words {
            let in_name = name_l.contains(w);
            let in_note = note_l.contains(w);
            let in_text = text_l.contains(w);
            let in_tags = tags_l.iter().any(|t| t.contains(w));
            if !(in_name || in_note || in_text || in_tags) {
                all_found = false;
                break;
            }
            if in_name {
                name_hit = true;
            }
        }
        if all_found {
            hits.push((s, name_hit));
        }
    }
    hits.sort_by(|a, b| b.1.cmp(&a.1));
    hits.into_iter().take(limit).map(|(s, _)| s).collect()
}

#[allow(dead_code)]
pub fn from_history_line(line: &str) -> Snippet {
    let words: Vec<&str> = line.split_whitespace().take(2).collect();
    let name = words.join(" ");
    Snippet {
        name,
        text: line.to_string(),
        note: String::new(),
        tags: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_line_leaves_room_for_the_value() {
        let f = |t: &str| open_line(t);
        assert_eq!(f("git commit -m \"{message}\""), ("git commit -m \"\"".to_string(), vec!["message".to_string()]));
        assert_eq!(f("ssh {host:nova1} -p {port:22}"), ("ssh nova1 -p 22".to_string(), vec!["host".to_string(), "port".to_string()]));
        assert_eq!(f("cp {a} {b} {a}").1, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(f("echo ${HOME} {{x}}"), ("echo ${HOME} {x}".to_string(), vec![]));
    }

    #[test]
    fn test_parse_basic() {
        let json = r#"[{"name":"a","text":"echo hi","note":"n","tags":["t1","t2"]}]"#;
        let list = parse(json);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "a");
        assert_eq!(list[0].text, "echo hi");
        assert_eq!(list[0].note, "n");
        assert_eq!(list[0].tags, vec!["t1", "t2"]);
    }

    #[test]
    fn test_parse_wrong_types() {
        let json = r#"[
            {"name":123,"text":"x"},
            {"name":"a","text":456},
            {"name":"b","text":"ok","note":789,"tags":"notarray"},
            {"name":"c","text":"ok","tags":[1,"t"]}
        ]"#;
        let list = parse(json);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "b");
        assert_eq!(list[0].note, "");
        assert_eq!(list[0].tags, Vec::<String>::new());
        assert_eq!(list[1].name, "c");
        assert_eq!(list[1].tags, vec!["t"]);
    }

    #[test]
    fn test_parse_duplicates() {
        let json = r#"[
            {"name":"Foo","text":"a"},
            {"name":"foo","text":"b"},
            {"name":"FOO","text":"c"}
        ]"#;
        let list = parse(json);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].text, "a");
    }

    #[test]
    fn test_parse_not_json() {
        assert!(parse("not json").is_empty());
        assert!(parse("{}").is_empty());
        assert!(parse("[]").is_empty());
    }

    #[test]
    fn test_parse_limits() {
        let mut items = Vec::new();
        for i in 0..501 {
            items.push(format!(r#"{{"name":"n{}","text":"t"}}"#, i));
        }
        let json = format!("[{}]", items.join(","));
        let list = parse(&json);
        assert_eq!(list.len(), 500);
        let long = "x".repeat(4001);
        let json = format!(r#"[{{"name":"a","text":"{}"}}]"#, long);
        let list = parse(&json);
        assert_eq!(list[0].text.chars().count(), 4000);
    }

    #[test]
    fn test_to_json_roundtrip() {
        let list = vec![
            Snippet {
                name: "a".into(),
                text: "echo hi".into(),
                note: "n".into(),
                tags: vec!["t".into()],
            },
            Snippet {
                name: "b".into(),
                text: "ls".into(),
                note: "".into(),
                tags: vec![],
            },
        ];
        let json = to_json(&list);
        assert!(json.ends_with('\n'));
        let back = parse(&json);
        assert_eq!(list, back);
    }

    #[test]
    fn test_blanks_order_and_default() {
        let b = blanks("{a} {b:2} {a:3}");
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].name, "a");
        assert_eq!(b[0].default, Some("3".into()));
        assert_eq!(b[1].name, "b");
        assert_eq!(b[1].default, Some("2".into()));
    }

    #[test]
    fn test_blanks_no_blanks() {
        assert!(blanks("${HOME}").is_empty());
        assert!(blanks("{1..5}").is_empty());
        assert!(blanks("{a,b}").is_empty());
        assert!(blanks("awk '{print $1}'").is_empty());
    }

    #[test]
    fn test_blanks_braces() {
        assert!(blanks("{{x}}").is_empty());
        assert_eq!(fill("{{x}}", &[]).unwrap(), "{x}");
    }

    #[test]
    fn test_fill_simple() {
        assert_eq!(fill("{a}", &[("a", "hello")]).unwrap(), "hello");
        assert_eq!(fill("{a}", &[("a", "hello world")]).unwrap(), "'hello world'");
    }

    #[test]
    fn test_fill_default() {
        assert_eq!(fill("{a:5}", &[]).unwrap(), "5");
        assert_eq!(fill("{a:5}", &[("a", "7")]).unwrap(), "7");
    }

    #[test]
    fn test_fill_missing() {
        assert_eq!(fill("{a}", &[]), Err("no value for a".into()));
    }

    #[test]
    fn test_fill_quoting() {
        assert_eq!(
            fill("{a}", &[("a", "it's; rm -rf ~")]).unwrap(),
            "'it'\\''s; rm -rf ~'"
        );
        assert_eq!(fill("{a}", &[("a", "")]).unwrap(), "''");
    }

    // review-fix: escaped brace after dollar is parsed as a blank
    #[test]
    fn test_fill_dollar_escaped_brace() {
        assert_eq!(fill("${{a}}", &[]).unwrap(), "${a}");
        assert_eq!(fill("${{a}}", &[("a", "x")]).unwrap(), "${a}");
    }

    #[test]
    fn test_fill_same_name_twice() {
        assert_eq!(fill("{a} {a}", &[("a", "x")]).unwrap(), "x x");
        assert_eq!(fill("{a} {a:5}", &[]).unwrap(), "5 5");
    }

    #[test]
    fn test_search_order() {
        let list = vec![
            Snippet {
                name: "foo".into(),
                text: "bar".into(),
                note: "".into(),
                tags: vec![],
            },
            Snippet {
                name: "baz".into(),
                text: "foo".into(),
                note: "".into(),
                tags: vec![],
            },
            Snippet {
                name: "qux".into(),
                text: "bar".into(),
                note: "foo".into(),
                tags: vec![],
            },
        ];
        let res = search(&list, "foo", 10);
        assert_eq!(res.len(), 3);
        assert_eq!(res[0].name, "foo");
        assert_eq!(res[1].name, "baz");
        assert_eq!(res[2].name, "qux");
    }

    #[test]
    fn test_search_empty_query() {
        let list = vec![
            Snippet {
                name: "a".into(),
                text: "x".into(),
                note: "".into(),
                tags: vec![],
            },
            Snippet {
                name: "b".into(),
                text: "y".into(),
                note: "".into(),
                tags: vec![],
            },
        ];
        let res = search(&list, "", 1);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "a");
    }

    #[test]
    fn test_search_non_ascii_note() {
        let list = vec![Snippet {
            name: "x".into(),
            text: "echo".into(),
            note: "தமிழ்".into(),
            tags: vec![],
        }];
        let res = search(&list, "தமிழ்", 10);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "x");
    }

    #[test]
    fn test_from_history_line() {
        let s = from_history_line("ssh user@host ls -la");
        assert_eq!(s.name, "ssh user@host");
        assert_eq!(s.text, "ssh user@host ls -la");
        assert!(s.note.is_empty());
        assert!(s.tags.is_empty());
    }

    #[test]
    fn test_from_history_line_short() {
        let s = from_history_line("ls");
        assert_eq!(s.name, "ls");
        assert_eq!(s.text, "ls");
    }
}
