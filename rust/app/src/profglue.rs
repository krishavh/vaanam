use super::*;

use std::cell::RefCell;
use std::collections::HashSet;

use serde_json::{Map, Value};

thread_local! {
    static BACK: RefCell<profedit::Back> = RefCell::new(profedit::Back::default());
}

fn config_path() -> std::path::PathBuf {
    config_dir_path().join("config.json")
}

fn toast_err(state: &Rc<RefCell<State>>, text: &str) {
    toast(state, text, 4000);
}

fn first_problem(problems: &[profedit::Problem]) -> String {
    problems
        .first()
        .map(|p| p.text.clone())
        .unwrap_or_else(|| "Invalid value".to_string())
}

fn write_root(state: &Rc<RefCell<State>>, root: &Map<String, Value>) -> bool {
    let text = match serde_json::to_string_pretty(root) {
        Ok(t) => t,
        Err(e) => {
            toast_err(state, &format!("Could not encode config: {e}"));
            return false;
        }
    };
    let text = format!("{text}\n");
    if let Err(e) = config::write_private(&config_path(), &text) {
        toast_err(state, &format!("Could not write config: {e}"));
        return false;
    }
    true
}

fn refresh_settings(state: &Rc<RefCell<State>>, root: &Map<String, Value>, back: Option<String>) {
    let settings = {
        let st = state.borrow();
        st.settings.clone()
    };
    settings.set_back(back);
    settings.refresh(Value::Object(root.clone()));
    settings.rebuild();
}

fn scheme_ids() -> Vec<String> {
    schemes().into_iter().map(|(id, _)| id).collect()
}

fn sky_names() -> Vec<String> {
    crate::themes::choices()
        .into_iter()
        .map(|s| s.to_string())
        .collect()
}

pub(crate) fn schemes() -> Vec<(String, String)> {
    let own = textlook::own_schemes();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for s in schemes::builtin().iter().chain(own.iter()) {
        if seen.insert(s.id.clone()) {
            out.push((s.id.clone(), s.name.clone()));
        }
    }
    out.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    out
}

fn draft_from_json(v: &Value) -> profedit::Draft {
    let get = |key: &str| -> String {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };
    profedit::Draft {
        name: get("name"),
        program: get("program"),
        folder: get("folder"),
        colours: get("colours"),
        sky: get("sky"),
        font_size: get("font_size"),
        env: get("env"),
    }
}

fn rule_from_json(v: &Value) -> profedit::RuleDraft {
    let get = |key: &str| -> String {
        v.get(key)
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string()
    };
    profedit::RuleDraft {
        on_host: v.get("on_host").and_then(|x| x.as_bool()).unwrap_or(false),
        pattern: get("pattern"),
        colours: get("colours"),
    }
}

fn old_name(v: &Value) -> Option<&str> {
    v.get("old").and_then(|x| x.as_str())
}

fn old_index(v: &Value) -> Option<usize> {
    v.get("index").and_then(|x| x.as_u64()).map(|n| n as usize)
}

fn number_arg(v: &Value) -> Option<usize> {
    v.as_u64().map(|n| n as usize)
}

fn name_arg(v: &Value) -> Option<&str> {
    v.as_str()
}

fn with_tilde(path: &str, home: &str) -> String {
    if home.is_empty() || home == "/" {
        return path.to_string();
    }
    if path == home {
        "~".to_string()
    } else if let Some(rest) = path.strip_prefix(home) {
        if rest.starts_with('/') {
            format!("~{}", rest)
        } else {
            path.to_string()
        }
    } else {
        path.to_string()
    }
}

fn draft_from(
    folder: Option<&str>,
    home: &str,
    running: Option<&str>,
    colours: Option<&str>,
    sky: Option<&str>,
    base: Option<&profedit::Draft>,
    name: String,
) -> profedit::Draft {
    let folder_text = match folder {
        Some(f) if !f.is_empty() => with_tilde(f, home),
        _ => String::new(),
    };
    let program = match running {
        Some(line) if !line.is_empty() => match workspace::keep_line(line) {
            Some(kept) => kept.lines().next().unwrap_or("").to_string(),
            None => base.map(|b| b.program.clone()).unwrap_or_default(),
        },
        _ => base.map(|b| b.program.clone()).unwrap_or_default(),
    };
    let colours_text = match colours {
        Some(c) if !c.is_empty() && c != "sky" => c.to_string(),
        _ => String::new(),
    };
    let sky_text = match sky {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => String::new(),
    };
    profedit::Draft {
        name,
        program,
        folder: folder_text,
        colours: colours_text,
        sky: sky_text,
        font_size: base.map(|b| b.font_size.clone()).unwrap_or_default(),
        env: base.map(|b| b.env.clone()).unwrap_or_default(),
    }
}

fn rule_from(host: Option<&str>, folder: Option<&str>, home: &str) -> profedit::RuleDraft {
    if let Some(h) = host {
        if !h.is_empty() {
            return profedit::RuleDraft {
                on_host: true,
                pattern: h.to_string(),
                colours: String::new(),
            };
        }
    }
    if let Some(f) = folder {
        if !f.is_empty() {
            let folder_text = with_tilde(f, home);
            return profedit::RuleDraft {
                on_host: false,
                pattern: folder_text,
                colours: String::new(),
            };
        }
    }
    profedit::RuleDraft {
        on_host: true,
        pattern: String::new(),
        colours: String::new(),
    }
}

fn keep_back(root: &Map<String, Value>) {
    BACK.with(|b| b.borrow_mut().keep(root));
}

fn apply(
    root: &mut Map<String, Value>,
    what: &str,
    value: &Value,
    schemes: &[String],
    skies: &[String],
) -> Result<Option<String>, String> {
    let draft_v = value.get("draft").unwrap_or(&Value::Null);
    let words = match what {
        "@prof:save" => {
            let name = draft_from_json(draft_v).name;
            format!("{} saved", name.trim())
        }
        "@prof:delete" => {
            let name = name_arg(value).unwrap_or("").trim().to_string();
            format!("{} deleted", name)
        }
        "@rule:save" => "Rule saved".to_string(),
        "@rule:delete" => "Rule deleted".to_string(),
        "@rule:up" => "Rule moved".to_string(),
        _ => return Err(format!("Unknown profile action: {what}")),
    };

    let mut changed = false;
    match what {
        "@prof:save" => {
            let draft = draft_from_json(draft_v);
            let old = old_name(value);
            match profedit::save(root, &draft, old, schemes, skies) {
                Ok(()) => changed = true,
                Err(problems) => return Err(first_problem(&problems)),
            }
        }
        "@prof:delete" => {
            let Some(name) = name_arg(value) else {
                return Err("Missing profile name".to_string());
            };
            if profedit::delete(root, name) {
                changed = true;
            } else {
                return Err("Profile not found".to_string());
            }
        }
        "@rule:save" => {
            let rule = rule_from_json(draft_v);
            let old = old_index(value);
            match profedit::save_rule(root, &rule, old, schemes) {
                Ok(()) => changed = true,
                Err(problems) => return Err(first_problem(&problems)),
            }
        }
        "@rule:delete" => {
            let Some(index) = number_arg(value) else {
                return Err("Missing rule index".to_string());
            };
            if profedit::delete_rule(root, index) {
                changed = true;
            } else {
                return Err("Rule not found".to_string());
            }
        }
        "@rule:up" => {
            let Some(index) = number_arg(value) else {
                return Err("Missing rule index".to_string());
            };
            if profedit::move_rule(root, index, true).is_some() {
                changed = true;
            } else {
                return Err("Rule not found".to_string());
            }
        }
        _ => {}
    }

    if changed {
        Ok(Some(words))
    } else {
        Ok(None)
    }
}

fn do_back(state: &Rc<RefCell<State>>, root: &mut Map<String, Value>) -> bool {
    let ok = BACK.with(|b| b.borrow_mut().back(root));
    if !ok {
        toast(state, "NOTHING TO GO BACK TO", 2500);
        return false;
    }
    if !write_root(state, root) {
        return false;
    }
    reload::reload_config(state);
    refresh_settings(state, root, None);
    toast(state, "BACK AS IT WAS", 2500);
    true
}

pub(crate) fn change(state: &Rc<RefCell<State>>, what: &str, value: &Value) -> bool {
    if !what.starts_with("@prof:") && !what.starts_with("@rule:") {
        return false;
    }

    if what == "@prof:from-tab" || what == "@rule:from-tab" {
        let path = config_path();
        let root = match config::read_json_or_empty(&path) {
            Ok(r) => r,
            Err(e) => {
                toast_err(state, &e);
                return true;
            }
        };
        let term = match active_term(state) {
            Some(t) => t,
            None => {
                toast(state, "NO TAB IN FRONT", 2500);
                return true;
            }
        };
        let home = std::env::var("HOME").unwrap_or_default();
        let folder = term.base_dir();
        let running: Option<String> = if running_in(&[term.clone()]).is_empty() {
            None
        } else {
            term.log().running().map(|r| r.line.clone())
        };
        let profile = term.dress().profile();
        let base = profile
            .as_ref()
            .and_then(|p| profedit::draft_of(&root, &p.name));
        let colours = base
            .as_ref()
            .map(|b| b.colours.clone())
            .filter(|c| !c.is_empty())
            .or_else(|| {
                profile
                    .as_ref()
                    .and_then(|p| p.colours.clone())
                    .filter(|c| !c.is_empty())
            })
            .or_else(|| {
                let w = term.dress().wanted();
                if w != "sky" && !w.is_empty() {
                    Some(w)
                } else {
                    None
                }
            });
        let sky = base
            .as_ref()
            .map(|b| b.sky.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                profile
                    .as_ref()
                    .and_then(|p| p.sky.clone())
                    .filter(|s| !s.is_empty())
            });
        let base_name = match profile.as_ref() {
            Some(p) => p.name.clone(),
            None => match folder.as_deref() {
                Some(f) if !f.is_empty() && f != home => f
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "Profile".to_string()),
                _ => "Profile".to_string(),
            },
        };
        let name = profedit::free_name(&root, &base_name);
        if what == "@prof:from-tab" {
            let draft = draft_from(
                folder.as_deref(),
                &home,
                running.as_deref(),
                colours.as_deref(),
                sky.as_deref(),
                base.as_ref(),
                name,
            );
            profview::open_draft(draft);
        } else {
            let host = running
                .as_deref()
                .and_then(|line| profiles::ssh_hosts(line).last().cloned())
                .or_else(|| term.place().far().map(|f| f.host.clone()));
            let rule = rule_from(host.as_deref(), folder.as_deref(), &home);
            profview::open_rule_draft(rule);
        }
        return true;
    }

    let path = config_path();
    let mut root = match config::read_json_or_empty(&path) {
        Ok(r) => r,
        Err(e) => {
            toast_err(state, &e);
            return true;
        }
    };

    if what == "@prof:back" {
        do_back(state, &mut root);
        return true;
    }

    let old_root = root.clone();
    let ids = scheme_ids();
    let skies = sky_names();
    let words = match apply(&mut root, what, value, &ids, &skies) {
        Ok(Some(w)) => w,
        Ok(None) => return true,
        Err(text) => {
            toast_err(state, &text);
            return true;
        }
    };

    keep_back(&old_root);
    if !write_root(state, &root) {
        return true;
    }
    reload::reload_config(state);
    refresh_settings(state, &root, Some(words.clone()));
    toast(state, &words.to_uppercase(), 2500);
    true
}

fn parse_field(text: &str) -> Option<(&str, String)> {
    let (field, value) = text.split_once('=')?;
    if field.is_empty() {
        return None;
    }
    let value = value.replace("\\n", "\n");
    Some((field, value))
}

pub(crate) fn step(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if step == "prof?" {
        println!("{}", profview::state_line());
        return true;
    }
    if step == "prof:draft?" {
        println!("{}", profview::draft_line());
        return true;
    }
    if let Some(name) = step.strip_prefix("prof:copy:") {
        return profview::open_copy(name);
    }
    if step == "prof:from-tab" {
        return change(state, "@prof:from-tab", &Value::Null);
    }
    if step == "rule:from-tab" {
        return change(state, "@rule:from-tab", &Value::Null);
    }
    if step == "prof:undo?" {
        let settings = {
            let st = state.borrow();
            st.settings.clone()
        };
        match settings.back_words() {
            Some(w) => println!("PROFUNDO shown=true words=\"{}\"", w),
            None => println!("PROFUNDO shown=false words=\"\""),
        }
        return true;
    }
    if step == "prof:add" {
        return profview::open_profile(None);
    }
    if let Some(name) = step.strip_prefix("prof:edit:") {
        return profview::open_profile(Some(name));
    }
    if let Some(rest) = step.strip_prefix("prof:field:") {
        let Some((field, value)) = parse_field(rest) else {
            return false;
        };
        let ok = profview::test_field(field, &value);
        if ok {
            let settings = {
                let st = state.borrow();
                st.settings.clone()
            };
            settings.rebuild();
        }
        return ok;
    }
    if step == "prof:save" {
        let had = profview::has_form();
        let _ = profview::press_save_now();
        return had;
    }
    if step == "prof:cancel" {
        profview::press_cancel_now();
        return true;
    }
    if let Some(name) = step.strip_prefix("prof:delete:") {
        return change(state, "@prof:delete", &Value::String(name.to_string()));
    }
    if step == "prof:back" {
        return change(state, "@prof:back", &Value::Null);
    }
    if step == "rule:add" {
        return profview::open_rule(None);
    }
    if let Some(n) = step.strip_prefix("rule:edit:") {
        let Ok(index) = n.parse::<usize>() else {
            return false;
        };
        return profview::open_rule(Some(index));
    }
    if step == "rule:save" {
        let had = profview::has_form();
        let _ = profview::press_save_now();
        return had;
    }
    if let Some(n) = step.strip_prefix("rule:delete:") {
        let Ok(index) = n.parse::<usize>() else {
            return false;
        };
        return change(state, "@rule:delete", &Value::from(index as u64));
    }
    if let Some(n) = step.strip_prefix("rule:up:") {
        let Ok(index) = n.parse::<usize>() else {
            return false;
        };
        return change(state, "@rule:up", &Value::from(index as u64));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_have_no_double_id() {
        let list = schemes();
        let mut seen = HashSet::new();
        for (id, _) in &list {
            assert!(seen.insert(id.clone()), "duplicate scheme id: {id}");
        }
    }

    #[test]
    fn parse_field_splits_and_decodes_newline() {
        assert_eq!(
            parse_field("name=hello\\nworld"),
            Some(("name", "hello\nworld".to_string()))
        );
        assert_eq!(parse_field("=x"), None);
        assert_eq!(parse_field("noequals"), None);
    }

    fn valid_draft(ids: &[String], skies: &[String]) -> Value {
        serde_json::json!({
            "name": "Test Profile",
            "program": "bash",
            "folder": "",
            "colours": ids.first().cloned().unwrap_or_default(),
            "sky": skies.first().cloned().unwrap_or_default(),
            "font_size": "",
            "env": ""
        })
    }

    #[test]
    fn apply_saves_new_profile_from_draft() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        let payload = serde_json::json!({"old": null, "draft": valid_draft(&ids, &skies)});
        let res = apply(&mut root, "@prof:save", &payload, &ids, &skies);
        match res {
            Ok(Some(words)) => assert_eq!(words, "Test Profile saved"),
            other => panic!("expected save, got {:?}", other),
        }
        assert!(profedit::names(&root).iter().any(|n| n == "Test Profile"));
    }

    #[test]
    fn apply_changes_existing_profile() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        let first = serde_json::json!({"old": null, "draft": valid_draft(&ids, &skies)});
        assert!(apply(&mut root, "@prof:save", &first, &ids, &skies).is_ok());
        let mut changed = valid_draft(&ids, &skies);
        if let Some(obj) = changed.as_object_mut() {
            obj.insert("name".to_string(), Value::String("Renamed".to_string()));
        }
        let payload = serde_json::json!({"old": "Test Profile", "draft": changed});
        let res = apply(&mut root, "@prof:save", &payload, &ids, &skies);
        match res {
            Ok(Some(words)) => assert_eq!(words, "Renamed saved"),
            other => panic!("expected save, got {:?}", other),
        }
        let names = profedit::names(&root);
        assert!(names.iter().any(|n| n == "Renamed"));
        assert!(!names.iter().any(|n| n == "Test Profile"));
    }

    #[test]
    fn apply_saves_rule_from_draft() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        let draft = serde_json::json!({
            "on_host": true,
            "pattern": "cargo",
            "colours": ids.first().cloned().unwrap_or_default()
        });
        let payload = serde_json::json!({"index": null, "draft": draft});
        let res = apply(&mut root, "@rule:save", &payload, &ids, &skies);
        match res {
            Ok(Some(words)) => assert_eq!(words, "Rule saved"),
            other => panic!("expected rule save, got {:?}", other),
        }
        assert_eq!(profedit::rules(&root).len(), 1);
    }

    #[test]
    fn apply_deletes_profile() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        let first = serde_json::json!({"old": null, "draft": valid_draft(&ids, &skies)});
        assert!(apply(&mut root, "@prof:save", &first, &ids, &skies).is_ok());
        let payload = Value::String("Test Profile".to_string());
        let res = apply(&mut root, "@prof:delete", &payload, &ids, &skies);
        match res {
            Ok(Some(words)) => assert_eq!(words, "Test Profile deleted"),
            other => panic!("expected delete, got {:?}", other),
        }
        assert!(profedit::names(&root).is_empty());
    }

    #[test]
    fn apply_moves_rule_up() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        for pat in ["first", "second"] {
            let draft = serde_json::json!({
                "on_host": true,
                "pattern": pat,
                "colours": ids.first().cloned().unwrap_or_default()
            });
            let payload = serde_json::json!({"index": null, "draft": draft});
            assert!(apply(&mut root, "@rule:save", &payload, &ids, &skies).is_ok());
        }
        let payload = Value::from(1u64);
        let res = apply(&mut root, "@rule:up", &payload, &ids, &skies);
        match res {
            Ok(Some(words)) => assert_eq!(words, "Rule moved"),
            other => panic!("expected move, got {:?}", other),
        }
        let rules = profedit::rules(&root);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].1.pattern, "second");
    }

    #[test]
    fn apply_unknown_action_is_error() {
        let mut root = Map::new();
        let ids = scheme_ids();
        let skies = sky_names();
        let res = apply(&mut root, "@prof:nope", &Value::Null, &ids, &skies);
        assert!(res.is_err());
    }

    #[test]
    fn draft_from_uses_home_tilde_and_running_line() {
        let base = profedit::Draft {
            name: "Base".to_string(),
            program: "bash".to_string(),
            folder: String::new(),
            colours: String::new(),
            sky: String::new(),
            font_size: "14".to_string(),
            env: "A=1".to_string(),
        };
        let d = draft_from(
            Some("/h/me/work"),
            "/h/me",
            Some("cargo run"),
            Some("nord"),
            Some("dawn"),
            Some(&base),
            "Work".to_string(),
        );
        assert_eq!(d.folder, "~/work");
        assert_eq!(d.program, "cargo run");
        assert_eq!(d.colours, "nord");
        assert_eq!(d.sky, "dawn");
        assert_eq!(d.font_size, "14");
        assert_eq!(d.env, "A=1");
    }

    #[test]
    fn draft_from_home_itself_and_sky_colours() {
        let d = draft_from(
            Some("/h/me"),
            "/h/me",
            None,
            Some("sky"),
            None,
            None,
            "Home".to_string(),
        );
        assert_eq!(d.folder, "~");
        assert_eq!(d.program, "");
        assert_eq!(d.colours, "");
        assert_eq!(d.sky, "");
    }

    #[test]
    fn draft_from_keeps_prefix_that_is_not_a_folder() {
        let d = draft_from(
            Some("/h/mexico"),
            "/h/me",
            None,
            None,
            None,
            None,
            "X".to_string(),
        );
        assert_eq!(d.folder, "/h/mexico");
    }

    #[test]
    fn rule_from_host_wins_over_folder() {
        let r = rule_from(Some("prod1"), Some("/h/me/work"), "/h/me");
        assert!(r.on_host);
        assert_eq!(r.pattern, "prod1");
    }

    #[test]
    fn rule_from_folder_uses_tilde() {
        let r = rule_from(None, Some("/h/me/work"), "/h/me");
        assert!(!r.on_host);
        assert_eq!(r.pattern, "~/work");
    }

    #[test]
    fn rule_from_nothing_is_empty_host() {
        let r = rule_from(None, None, "/h/me");
        assert!(r.on_host);
        assert_eq!(r.pattern, "");
    }

    #[test]
    fn with_tilde_handles_home_and_edges() {
        assert_eq!(with_tilde("/h/me/work", "/h/me"), "~/work");
        assert_eq!(with_tilde("/h/me", "/h/me"), "~");
        assert_eq!(with_tilde("/h/mexico", "/h/me"), "/h/mexico");
        assert_eq!(with_tilde("/foo", ""), "/foo");
        assert_eq!(with_tilde("/foo", "/"), "/foo");
        assert_eq!(with_tilde("/", "/"), "/");
    }

    #[test]
    fn draft_from_drops_secret_assignment_line() {
        let base = profedit::Draft {
            name: "Base".to_string(),
            program: "zsh".to_string(),
            folder: String::new(),
            colours: String::new(),
            sky: String::new(),
            font_size: String::new(),
            env: String::new(),
        };
        let d = draft_from(
            None,
            "/h/me",
            Some("GITHUB_TOKEN=abc123secret make"),
            None,
            None,
            Some(&base),
            "Work".to_string(),
        );
        assert_eq!(d.program, "zsh");
    }
}
