use super::*;

use std::cell::RefCell;

use serde_json::{Map, Value};

thread_local! {
    static LOST: RefCell<Option<(workspace::Workspace, Option<Value>)>> = RefCell::new(None);
}

fn config_path() -> std::path::PathBuf {
    config_dir_path().join("config.json")
}

fn toast_err(state: &Rc<RefCell<State>>, text: &str) {
    toast(state, text, 4000);
}

fn read_root(state: &Rc<RefCell<State>>) -> Option<Map<String, Value>> {
    match config::read_json_or_empty(&config_path()) {
        Ok(r) => Some(r),
        Err(e) => {
            toast_err(state, &e);
            None
        }
    }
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

/// Move the key of a workspace. `to` None removes it. Returns what was removed or moved.
fn move_key(root: &mut Map<String, Value>, from: &str, to: Option<&str>) -> Option<Value> {
    let keys = root.get_mut("keys")?.as_object_mut()?;
    let removed = keys.remove(from)?;
    if let Some(to) = to {
        keys.insert(to.to_string(), removed.clone());
    }
    Some(removed)
}

fn after(state: &Rc<RefCell<State>>) {
    let cfg = state.borrow().cfg.clone();
    userkeysglue::load(&cfg);
    let settings = state.borrow().settings.clone();
    settings.rebuild();
}

/// A workspace was renamed (`Some`) or deleted (`None`): move or remove its key.
pub(crate) fn name_changed(state: &Rc<RefCell<State>>, old: &str, new: Option<&str>) {
    let from_key = format!("workspace:{}", old);
    let to_key = new.map(|n| format!("workspace:{}", n));
    if let Some(mut root) = read_root(state) {
        if move_key(&mut root, &from_key, to_key.as_deref()).is_some()
            && write_root(state, &root)
        {
            reload::reload_config(state);
        }
    }
    after(state);
}

/// A workspace was saved: the key table may now name it.
pub(crate) fn names_changed(state: &Rc<RefCell<State>>) {
    after(state);
}

fn take_key(state: &Rc<RefCell<State>>, id: &str) -> Option<Value> {
    let mut root = read_root(state)?;
    let removed = move_key(&mut root, id, None)?;
    if write_root(state, &root) {
        reload::reload_config(state);
    }
    Some(removed)
}

fn put_key(state: &Rc<RefCell<State>>, id: &str, key: &Value) {
    let Some(mut root) = read_root(state) else {
        return;
    };
    let Some(keys) = root.get_mut("keys").and_then(|v| v.as_object_mut()) else {
        return;
    };
    if keys.contains_key(id) {
        return;
    }
    keys.insert(id.to_string(), key.clone());
    if write_root(state, &root) {
        reload::reload_config(state);
    }
}

/// The workspaces on disk, for the list.
pub(crate) fn items() -> Vec<wsview::Item> {
    workspace::list(&focus_data_dir())
        .into_iter()
        .map(|(name, detail)| wsview::Item { name, detail })
        .collect()
}

/// The name of the workspace that Undo brings back.
pub(crate) fn undo_name() -> Option<String> {
    LOST.with(|c| c.borrow().as_ref().map(|(w, _)| w.name.clone()))
}

/// Forget what Undo brings back (the settings window closed).
pub(crate) fn forget() {
    LOST.with(|c| *c.borrow_mut() = None);
}

/// An event of the list. False when it is not for us.
pub(crate) fn change(state: &Rc<RefCell<State>>, what: &str, value: &Value) -> bool {
    if !what.starts_with("@ws:") {
        return false;
    }
    match what {
        "@ws:open" => {
            let Some(name) = value.as_str() else {
                return true;
            };
            let sv = state.borrow().settings.clone();
            if sv.is_open() {
                sv.close();
            }
            let _ = windowglue::open(state, name);
        }
        "@ws:save" => {
            let Some(name) = value.get("name").and_then(|v| v.as_str()) else {
                return true;
            };
            let replace = value
                .get("replace")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if workspace::exists(&focus_data_dir(), name) && !replace {
                toast(
                    state,
                    &format!("{} IS THERE ALREADY", name.to_uppercase()),
                    2500,
                );
                return true;
            }
            let _ = windowglue::save_as(state, name);
        }
        "@ws:rename" => {
            let Some(old) = value.get("old").and_then(|v| v.as_str()) else {
                return true;
            };
            let Some(new) = value.get("new").and_then(|v| v.as_str()) else {
                return true;
            };
            if workspace::exists(&focus_data_dir(), new)
                && old.to_lowercase() != new.to_lowercase()
            {
                toast(
                    state,
                    &format!("{} IS THERE ALREADY", new.to_uppercase()),
                    2500,
                );
                return true;
            }
            match workspace::rename(&focus_data_dir(), old, new) {
                Ok(clean) => {
                    name_changed(state, old, Some(&clean));
                    toast(
                        state,
                        &format!(
                            "WORKSPACE {} IS NOW {}",
                            old.to_uppercase(),
                            clean.to_uppercase()
                        ),
                        2500,
                    );
                }
                Err(e) => {
                    eprintln!("vaanam-rs: rename workspace: {}", e);
                    toast(state, "COULD NOT RENAME THE WORKSPACE", 2500);
                }
            }
        }
        "@ws:delete" => {
            let Some(name) = value.as_str() else {
                return true;
            };
            let Some(w) = workspace::load(&focus_data_dir(), name) else {
                toast(
                    state,
                    &format!("NO WORKSPACE {}", name.to_uppercase()),
                    2500,
                );
                return true;
            };
            match workspace::delete(&focus_data_dir(), name) {
                Ok(()) => {
                    let key = take_key(state, &format!("workspace:{}", name));
                    LOST.with(|c| *c.borrow_mut() = Some((w, key)));
                    toast(
                        state,
                        &format!("WORKSPACE {} DELETED", name.to_uppercase()),
                        2500,
                    );
                    after(state);
                }
                Err(e) => {
                    eprintln!("vaanam-rs: delete workspace: {}", e);
                    toast(state, "COULD NOT DELETE THE WORKSPACE", 2500);
                }
            }
        }
        "@ws:undo" => {
            let taken = LOST.with(|c| c.borrow_mut().take());
            let Some((w, key)) = taken else {
                toast(state, "NOTHING TO GO BACK TO", 2500);
                return true;
            };
            if workspace::exists(&focus_data_dir(), &w.name) {
                toast(
                    state,
                    &format!("{} IS THERE ALREADY", w.name.to_uppercase()),
                    2500,
                );
                LOST.with(|c| *c.borrow_mut() = Some((w, key)));
                return true;
            }
            match workspace::save(&focus_data_dir(), &w) {
                Ok(_) => {
                    if let Some(k) = key {
                        put_key(state, &format!("workspace:{}", w.name), &k);
                    }
                    toast(
                        state,
                        &format!("WORKSPACE {} IS BACK", w.name.to_uppercase()),
                        2500,
                    );
                    after(state);
                }
                Err(e) => {
                    eprintln!("vaanam-rs: save workspace: {}", e);
                    toast(state, "COULD NOT SAVE THE WORKSPACE", 2500);
                    LOST.with(|c| *c.borrow_mut() = Some((w, key)));
                }
            }
        }
        _ => {}
    }
    true
}

/// Script steps for tests. False when the step is not for us.
pub(crate) fn step(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if step == "ws?" {
        println!("{}", wsview::state_line());
        let undo = undo_name().unwrap_or_else(|| "-".to_string());
        let list: Vec<String> = items()
            .into_iter()
            .map(|it| format!("{} [{}]", it.name, it.detail))
            .collect();
        println!("WSLIST undo={} items={}", undo, list.join(" | "));
        return true;
    }
    if step == "ws:add" {
        wsview::open_save();
        return true;
    }
    if let Some(name) = step.strip_prefix("ws:edit:") {
        let _ = wsview::open_rename(name);
        return true;
    }
    if let Some(text) = step.strip_prefix("ws:text:") {
        let _ = wsview::type_text(text);
        return true;
    }
    if step == "ws:press" {
        let _ = wsview::press_now();
        return true;
    }
    if let Some(name) = step.strip_prefix("ws:delete:") {
        let _ = change(state, "@ws:delete", &Value::String(name.to_string()));
        return true;
    }
    if let Some(name) = step.strip_prefix("ws:open:") {
        let _ = change(state, "@ws:open", &Value::String(name.to_string()));
        return true;
    }
    if step == "ws:undo" {
        let _ = change(state, "@ws:undo", &Value::Null);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_with_keys(keys: Value) -> Map<String, Value> {
        let mut root = Map::new();
        root.insert("keys".to_string(), keys);
        root
    }

    #[test]
    fn move_key_moves() {
        let mut root = root_with_keys(serde_json::json!({
            "workspace:old": "Ctrl+Alt+1",
            "new-tab": "Ctrl+Shift+T"
        }));
        let got = move_key(&mut root, "workspace:old", Some("workspace:new"));
        assert_eq!(got, Some(Value::String("Ctrl+Alt+1".to_string())));
        let keys = root.get("keys").and_then(|v| v.as_object());
        assert!(keys.is_some());
        if let Some(k) = keys {
            assert_eq!(k.get("workspace:old"), None);
            assert_eq!(
                k.get("workspace:new"),
                Some(&Value::String("Ctrl+Alt+1".to_string()))
            );
            assert_eq!(
                k.get("new-tab"),
                Some(&Value::String("Ctrl+Shift+T".to_string()))
            );
        }
    }

    #[test]
    fn move_key_removes() {
        let mut root = root_with_keys(serde_json::json!({
            "workspace:old": "Ctrl+Alt+1",
            "new-tab": "Ctrl+Shift+T"
        }));
        let got = move_key(&mut root, "workspace:old", None);
        assert_eq!(got, Some(Value::String("Ctrl+Alt+1".to_string())));
        let keys = root.get("keys").and_then(|v| v.as_object());
        assert!(keys.is_some());
        if let Some(k) = keys {
            assert_eq!(k.get("workspace:old"), None);
            assert_eq!(
                k.get("new-tab"),
                Some(&Value::String("Ctrl+Shift+T".to_string()))
            );
        }
    }

    #[test]
    fn move_key_without_key_is_none() {
        let mut root = root_with_keys(serde_json::json!({
            "new-tab": "Ctrl+Shift+T"
        }));
        let got = move_key(&mut root, "workspace:old", Some("workspace:new"));
        assert_eq!(got, None);
        let keys = root.get("keys").and_then(|v| v.as_object());
        assert!(keys.is_some());
        if let Some(k) = keys {
            assert_eq!(k.get("workspace:new"), None);
            assert_eq!(
                k.get("new-tab"),
                Some(&Value::String("Ctrl+Shift+T".to_string()))
            );
        }
    }

    #[test]
    fn move_key_leaves_other_keys_alone() {
        let mut root = root_with_keys(serde_json::json!({
            "workspace:a": "Ctrl+Alt+1",
            "workspace:b": "Ctrl+Alt+2",
            "new-tab": "Ctrl+Shift+T"
        }));
        let got = move_key(&mut root, "workspace:a", Some("workspace:c"));
        assert_eq!(got, Some(Value::String("Ctrl+Alt+1".to_string())));
        let keys = root.get("keys").and_then(|v| v.as_object());
        assert!(keys.is_some());
        if let Some(k) = keys {
            assert_eq!(
                k.get("workspace:b"),
                Some(&Value::String("Ctrl+Alt+2".to_string()))
            );
            assert_eq!(
                k.get("new-tab"),
                Some(&Value::String("Ctrl+Shift+T".to_string()))
            );
            assert_eq!(
                k.get("workspace:c"),
                Some(&Value::String("Ctrl+Alt+1".to_string()))
            );
        }
    }

    #[test]
    fn move_key_leaves_text_keys_alone() {
        let mut root = root_with_keys(Value::String("not an object".to_string()));
        let got = move_key(&mut root, "workspace:old", Some("workspace:new"));
        assert_eq!(got, None);
        assert_eq!(
            root.get("keys"),
            Some(&Value::String("not an object".to_string()))
        );
    }

    #[test]
    fn move_key_replaces_taken_target() {
        let mut root = root_with_keys(serde_json::json!({
            "workspace:old": "Ctrl+Alt+1",
            "workspace:new": "Ctrl+Alt+9"
        }));
        let got = move_key(&mut root, "workspace:old", Some("workspace:new"));
        assert_eq!(got, Some(Value::String("Ctrl+Alt+1".to_string())));
        let keys = root.get("keys").and_then(|v| v.as_object());
        assert!(keys.is_some());
        if let Some(k) = keys {
            assert_eq!(k.get("workspace:old"), None);
            assert_eq!(
                k.get("workspace:new"),
                Some(&Value::String("Ctrl+Alt+1".to_string()))
            );
        }
    }
}
