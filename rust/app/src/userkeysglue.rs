//! User keys, step 2: joins the pure key table (`userkeys.rs`) to the window.
//! Part of the window: works on the `State` of main.rs.

use super::*;
use std::cell::{Cell, RefCell};
use std::time::Duration;

thread_local! {
    static KEYS: RefCell<Rc<userkeys::Keys>> = RefCell::new(Rc::new(userkeys::Keys::default()));
    static WAIT: Cell<u32> = const { Cell::new(0) };
    static COUNT: Cell<u32> = const { Cell::new(0) };
    static SIGN: RefCell<Option<gtk4::Label>> = const { RefCell::new(None) };
    static ASK: RefCell<Option<Ask>> = const { RefCell::new(None) };
    static PREFIX_TEXT: RefCell<String> = RefCell::new(String::new());
    static KEY_SET: RefCell<String> = RefCell::new(String::new());
    static PROFILES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static WORKSPACES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    pub id: String,
    pub tried: Option<String>,
    pub says: String,
    pub after: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Done,
    Shell,
    Go,
}

pub(crate) enum CopyUse {
    NotMine,
    Swallowed,
    Action {
        id: String,
        index: usize,
        digit: Option<usize>,
        name: String,
    },
}

fn with_named(
    mut rows: Vec<userkeys::Row>,
    names: &[String],
    id_prefix: &str,
    label_prefix: &str,
) -> Vec<userkeys::Row> {
    for name in names {
        rows.push(userkeys::Row {
            id: format!("{}{}", id_prefix, name),
            label: format!("{}{}", label_prefix, name),
            keys: String::new(),
        });
    }
    rows
}

fn with_profiles(rows: Vec<userkeys::Row>, names: &[String]) -> Vec<userkeys::Row> {
    with_named(rows, names, "profile:", "Start ")
}

fn with_workspaces(rows: Vec<userkeys::Row>, names: &[String]) -> Vec<userkeys::Row> {
    with_named(rows, names, "workspace:", "Open workspace ")
}

/// Resolve the user key table from the config. No window needed.
pub(crate) fn load(cfg: &config::Config) {
    let mac = crate::os::is_mac();
    let rows = keymap::rows(mac);
    let names: Vec<String> = cfg.profiles.iter().map(|p| p.name.clone()).collect();
    PROFILES.with(|p| *p.borrow_mut() = names.clone());
    let rows = with_profiles(rows, &names);
    let ws_names: Vec<String> = workspace::list(&focus_data_dir())
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    WORKSPACES.with(|w| *w.borrow_mut() = ws_names.clone());
    let rows = with_workspaces(rows, &ws_names);
    let keys = userkeys::resolve(&rows, &cfg.keys, &cfg.key_set, &cfg.key_prefix, mac);
    keymap::set_user(keys.overrides());
    PREFIX_TEXT.with(|p| *p.borrow_mut() = keys.prefix_text());
    KEY_SET.with(|s| *s.borrow_mut() = cfg.key_set.clone());
    KEYS.with(|k| *k.borrow_mut() = Rc::new(keys));
}

pub(crate) fn current() -> Rc<userkeys::Keys> {
    KEYS.with(|k| k.borrow().clone())
}

pub(crate) fn asking() -> Option<Ask> {
    ASK.with(|a| a.borrow().clone())
}

/// Reload the keys and refresh everything that shows them.
pub(crate) fn reload(state: &Rc<RefCell<State>>) {
    let cfg = state.borrow().cfg.clone();
    load(&cfg);
    end_wait();
    let topbar = state.borrow().topbar.clone();
    topbar.refresh_tips();
    if crate::os::is_mac() {
        let app = state.borrow().window.application();
        if let Some(app) = app {
            crate::appmenu::refresh(&app, &is_supported);
        }
    }
    let settings = state.borrow().settings.clone();
    settings.rebuild();
    if let Some(msg) = wrong_message(&current()) {
        toast(state, &msg, 5000);
    }
}

fn wrong_message(keys: &userkeys::Keys) -> Option<String> {
    let wrong: Vec<&userkeys::Problem> = keys.problems.iter().filter(|p| p.wrong).collect();
    let first = wrong.first()?;
    let mut msg = format!("KEYS  \u{00b7}  {}: {}", first.place, first.text);
    if wrong.len() > 1 {
        msg.push_str(&format!("  \u{00b7}  AND {} MORE", wrong.len() - 1));
    }
    Some(msg)
}

fn own_label(what: &userkeys::What) -> String {
    match what {
        userkeys::What::Text(t) => t.clone(),
        userkeys::What::Send(_) => "sends an escape code".to_string(),
    }
}

fn press_of(keyval: gdk::Key, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> userkeys::Press {
    let ch = keyval.to_unicode().filter(|c| !c.is_control());
    let gname = keyval.name().map(|n| n.to_string()).unwrap_or_default();
    let name = userkeys::key_name(&gname, keyval.to_unicode(), shift);
    userkeys::Press { ctrl, shift, alt, cmd, name, ch }
}

pub(crate) fn key(state: &Rc<RefCell<State>>, keyval: gdk::Key, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> Use {
    if is_modifier_key(keyval) {
        return Use::Go;
    }
    press(state, &press_of(keyval, ctrl, shift, alt, cmd))
}

fn at_prompt(state: &Rc<RefCell<State>>) -> bool {
    active_term(state).map_or(true, |t| running_in(&[t]).is_empty())
}

fn show_sign(state: &Rc<RefCell<State>>, text: &str) {
    let mac = crate::os::is_mac();
    let pretty = keymap::pretty(text, mac);
    let need_new = SIGN.with(|s| s.borrow().is_none());
    if need_new {
        let label = gtk4::Label::new(None);
        label.add_css_class("vaanam-keycap");
        label.set_halign(gtk4::Align::End);
        label.set_valign(gtk4::Align::End);
        label.set_margin_end(18);
        label.set_margin_bottom(18);
        label.set_can_target(false);
        let overlay = state.borrow().overlay.clone();
        overlay.add_overlay(&label);
        SIGN.with(|s| *s.borrow_mut() = Some(label));
    }
    SIGN.with(|s| {
        if let Some(label) = s.borrow().as_ref() {
            label.set_text(&format!("{} \u{2026}", pretty));
            label.set_visible(true);
        }
    });
}

fn hide_sign() {
    SIGN.with(|s| {
        if let Some(label) = s.borrow().as_ref() {
            label.set_visible(false);
        }
    });
}

fn end_wait() {
    WAIT.set(0);
    hide_sign();
}

fn no_action_toast(state: &Rc<RefCell<State>>, keys: &userkeys::Keys, p: &userkeys::Press) {
    let mac = crate::os::is_mac();
    let prefix = keys.prefix_text();
    let key_text = userkeys::key_of_press(p).text("", mac);
    let msg = format!("{} {}  \u{00b7}  NO ACTION", prefix, key_text);
    toast(state, &msg, 1500);
}

fn start_wait(state: &Rc<RefCell<State>>, keys: &userkeys::Keys) {
    let n = COUNT.get().wrapping_add(1);
    COUNT.set(n);
    WAIT.set(n);
    show_sign(state, &keys.prefix_text());
    crate::timers::timeout_add_local_once(Duration::from_secs(5), move || {
        if WAIT.get() == n {
            WAIT.set(0);
            hide_sign();
        }
    });
}

pub(crate) fn press(state: &Rc<RefCell<State>>, p: &userkeys::Press) -> Use {
    let keys = current();
    if WAIT.get() != 0 {
        end_wait();
        if p.name == "esc" && !p.ctrl && !p.shift && !p.alt && !p.cmd {
            return Use::Done;
        }
        if keys.is_prefix(p) {
            note_typed_active(state);
            return Use::Shell;
        }
        if let Some(hit) = keys.find(p, true) {
            match hit {
                userkeys::Hit::Own(i) => {
                    if own(state, i) == Use::Shell {
                        toast(state, "OWN TEXTS WORK ONLY AT THE PROMPT", 2000);
                    }
                    return Use::Done;
                }
                userkeys::Hit::Action { id, index, digit, .. } => {
                    act(state, &id, index, digit, &p.name);
                    return Use::Done;
                }
            }
        }
        no_action_toast(state, &keys, p);
        return Use::Done;
    }
    if keys.is_prefix(p) {
        start_wait(state, &keys);
        return Use::Done;
    }
    if let Some(hit) = keys.find(p, false) {
        match hit {
            userkeys::Hit::Own(i) => return own(state, i),
            userkeys::Hit::Action { id, index, digit, .. } => {
                if keys.changed.contains(&id) {
                    return act(state, &id, index, digit, &p.name);
                }
                return Use::Go;
            }
        }
    }
    if let Some(owner) = keys.default_owner(p) {
        if keys.changed.contains(owner) {
            if owner == "resolve" && p.name == "enter" && at_prompt(state) {
                return Use::Done;
            }
            note_typed_active(state);
            return Use::Shell;
        }
    }
    Use::Go
}

pub(crate) fn run_hit(
    state: &Rc<RefCell<State>>,
    id: &str,
    index: usize,
    digit: Option<usize>,
    name: &str,
) {
    let _ = act(state, id, index, digit, name);
}

pub(crate) fn copy_press(
    state: &Rc<RefCell<State>>,
    keyval: gdk::Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> CopyUse {
    let p = press_of(keyval, ctrl, shift, alt, cmd);
    let keys = current();
    if WAIT.get() != 0 {
        end_wait();
        if p.name == "esc" && !p.ctrl && !p.shift && !p.alt && !p.cmd {
            return CopyUse::Swallowed;
        }
        if keys.is_prefix(&p) {
            return CopyUse::NotMine;
        }
        if let Some(hit) = keys.find(&p, true) {
            match hit {
                userkeys::Hit::Own(_) => {
                    toast(state, "NOT IN COPY MODE", 1500);
                    return CopyUse::Swallowed;
                }
                userkeys::Hit::Action { id, index, digit, .. } => {
                    return CopyUse::Action { id, index, digit, name: p.name };
                }
            }
        }
        no_action_toast(state, &keys, &p);
        return CopyUse::Swallowed;
    }
    if keys.is_prefix(&p) {
        start_wait(state, &keys);
        return CopyUse::Swallowed;
    }
    if let Some(hit) = keys.find(&p, false) {
        match hit {
            userkeys::Hit::Own(_) => {
                toast(state, "NOT IN COPY MODE", 1500);
                return CopyUse::Swallowed;
            }
            userkeys::Hit::Action { id, index, digit, .. } => {
                if keys.changed.contains(&id) {
                    return CopyUse::Action { id, index, digit, name: p.name };
                }
                return CopyUse::NotMine;
            }
        }
    }
    CopyUse::NotMine
}

fn act(state: &Rc<RefCell<State>>, id: &str, index: usize, digit: Option<usize>, name: &str) -> Use {
    match id {
        "ghost-accept" | "ghost-word" | "ghost-hide" | "resolve" => {
            let ghost = match id {
                "ghost-accept" => ghost_key(state, "Tab"),
                "ghost-word" => ghost_key(state, "CtrlRight"),
                "ghost-hide" => ghost_key(state, "Esc"),
                _ => ghost_key(state, "CtrlEnter"),
            };
            if ghost {
                return Use::Done;
            }
            if id == "resolve" && name == "enter" && at_prompt(state) {
                return Use::Done;
            }
            note_typed_active(state);
            return Use::Shell;
        }
        "word-move" | "line-move" => {
            let cmd = id == "line-move";
            let key = if index == 0 { "left" } else { "right" };
            if let Some(text) = crate::os::mac_text_key(key, false, false, !cmd, cmd) {
                if let Some(term) = active_term(state) {
                    term.feed_text(text);
                    return Use::Done;
                }
            }
            return Use::Go;
        }
        "word-delete" | "line-delete" => {
            let cmd = id == "line-delete";
            if let Some(text) = crate::os::mac_text_key("backspace", false, false, !cmd, cmd) {
                if let Some(term) = active_term(state) {
                    term.feed_text(text);
                    return Use::Done;
                }
            }
            return Use::Go;
        }
        "next-pane" | "prev-pane" => {
            let dir = match name {
                "left" => Some(Dir::Left),
                "right" => Some(Dir::Right),
                "up" => Some(Dir::Up),
                "down" => Some(Dir::Down),
                _ => None,
            };
            if let Some(dir) = dir {
                let panes = {
                    let st = state.borrow();
                    active_tab(&st).map(|tab| tab.panes.clone())
                };
                if let Some(panes) = panes {
                    panes.focus_dir(dir);
                }
                return Use::Done;
            }
            run_action(state, id, digit, coach::Via::Key);
            return Use::Done;
        }
        "open-link" => return Use::Go,
        _ => {
            run_action(state, id, digit, coach::Via::Key);
            return Use::Done;
        }
    }
}

fn own(state: &Rc<RefCell<State>>, i: usize) -> Use {
    let keys = current();
    let Some(entry) = keys.own.get(i) else {
        return Use::Go;
    };
    if textglue::copy_open(state) {
        textglue::copy_leave(state);
        toast(state, "NOT IN COPY MODE", 1500);
        return Use::Done;
    }
    match &entry.what {
        userkeys::What::Text(text) => {
            if let Some(term) = active_term(state) {
                if !running_in(&[term.clone()]).is_empty() {
                    return Use::Shell;
                }
                term.feed_text(text);
                return Use::Done;
            }
            Use::Go
        }
        userkeys::What::Send(bytes) => {
            if let Some(term) = active_term(state) {
                term.feed_raw(bytes);
                return Use::Done;
            }
            Use::Go
        }
    }
}

/// Mouse buttons 2, 3, 8 and 9 can be bound to actions or own entries.
pub(crate) fn wire_mouse(state: &Rc<RefCell<State>>) {
    let gesture = gtk4::GestureClick::new();
    gesture.set_button(0);
    gesture.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let st = state.clone();
    gesture.connect_pressed(move |g, _n, _x, _y| {
        crate::crash::guard("keys_mouse", || {
            if st.borrow().input_locked.get() {
                return;
            }
            let button = g.current_button();
            let name = match button {
                1 => return,
                2 => "middleclick",
                3 => "rightclick",
                8 => "button8",
                9 => "button9",
                _ => return,
            };
            let mods = g.current_event_state();
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
            let alt = mods.contains(gdk::ModifierType::ALT_MASK);
            let cmd = mods.contains(gdk::ModifierType::SUPER_MASK)
                || mods.contains(gdk::ModifierType::META_MASK);
            let p = userkeys::Press { ctrl, shift, alt, cmd, name: name.to_string(), ch: None };
            let keys = current();
            let hit = keys.find(&p, false);
            let run = match &hit {
                Some(userkeys::Hit::Own(_)) => true,
                Some(userkeys::Hit::Action { id, .. }) => keys.changed.contains(id),
                None => false,
            };
            if !run {
                g.set_state(gtk4::EventSequenceState::Denied);
                return;
            }
            g.set_state(gtk4::EventSequenceState::Claimed);
            match hit {
                Some(userkeys::Hit::Own(i)) => {
                    own(&st, i);
                }
                Some(userkeys::Hit::Action { id, index, digit, .. }) => {
                    act(&st, &id, index, digit, &p.name);
                }
                None => {}
            }
        });
    });
    let win = state.borrow().window.clone();
    win.add_controller(gesture);
}

/// True when the modifiers open a link with a click.
pub(crate) fn opens_link(ctrl: bool, shift: bool, alt: bool, cmd: bool) -> bool {
    let keys = current();
    if keys.changed.contains("open-link") {
        let p = userkeys::Press { ctrl, shift, alt, cmd, name: "click".to_string(), ch: None };
        if let Some((_, list)) = keys.actions.iter().find(|(id, _)| id == "open-link") {
            return list.iter().any(|k| k.matches(&p));
        }
        return false;
    }
    if crate::os::is_mac() { cmd } else { ctrl }
}

fn label_of(id: &str) -> String {
    if let Some(name) = id.strip_prefix("profile:") {
        return format!("Start {}", name);
    }
    if let Some(name) = id.strip_prefix("workspace:") {
        return format!("Open workspace {}", name);
    }
    if let Some(row) = keymap::all().iter().find(|r| r.id == id) {
        return row.label.to_string();
    }
    id.to_string()
}

pub(crate) fn keys_of(id: &str) -> String {
    let mac = crate::os::is_mac();
    let keys = current();
    keys.actions.iter()
        .find(|(aid, _)| aid == id)
        .map(|(_, list)| {
            list.iter()
                .map(|k| keymap::pretty(&k.text(&keys.prefix_text(), mac), mac))
                .collect::<Vec<_>>()
                .join(" or ")
        })
        .unwrap_or_default()
}

fn rebuild_settings(state: &Rc<RefCell<State>>) {
    let settings = state.borrow().settings.clone();
    settings.rebuild();
}

pub(crate) fn settings_ask(state: &Rc<RefCell<State>>, what: &str, id: &str) {
    match what {
        "@key:start" => {
            ASK.with(|a| {
                *a.borrow_mut() = Some(Ask {
                    id: id.to_string(),
                    tried: None,
                    says: "Press the new key. Esc stops.".to_string(),
                    after: false,
                });
            });
            rebuild_settings(state);
        }
        "@key:off" => {
            write(state, |root| userkeys::edit(root, id, Some("")));
            ASK.with(|a| *a.borrow_mut() = None);
            rebuild_settings(state);
        }
        "@key:default" => {
            write(state, |root| userkeys::edit(root, id, None));
            ASK.with(|a| *a.borrow_mut() = None);
            rebuild_settings(state);
        }
        "@key:all" => {
            write(state, |root| userkeys::give_back(root, "*"));
            ASK.with(|a| *a.borrow_mut() = None);
            rebuild_settings(state);
        }
        _ => {}
    }
}

fn say(tried: Option<String>, says: String) {
    ASK.with(|a| {
        if let Some(slot) = a.borrow_mut().as_mut() {
            slot.tried = tried;
            slot.says = says;
        }
    });
}

pub(crate) fn settings_key(state: &Rc<RefCell<State>>, p: &userkeys::Press) -> bool {
    let Some(ask) = ASK.with(|a| a.borrow().clone()) else {
        return false;
    };
    let mac = crate::os::is_mac();
    if p.name == "esc" && !p.ctrl && !p.shift && !p.alt && !p.cmd {
        ASK.with(|a| *a.borrow_mut() = None);
        rebuild_settings(state);
        return true;
    }
    let keys = current();
    if !ask.after && ask.id != "key_prefix" && keys.is_prefix(p) {
        ASK.with(|a| {
            if let Some(slot) = a.borrow_mut().as_mut() {
                slot.after = true;
            }
        });
        say(None, format!("{}, then the second key. Esc stops.", keys.prefix_text()));
        rebuild_settings(state);
        return true;
    }
    if ask.after && keys.is_prefix(p) {
        say(ask.tried.clone(), format!("{} two times sends the key to the program. Press another key.", keys.prefix_text()));
        rebuild_settings(state);
        return true;
    }
    let mut key = userkeys::key_of_press(p);
    if ask.after {
        key.prefix = true;
    }
    let file_text = key.text("Prefix", mac);
    let read_text = keymap::pretty(&key.text(&keys.prefix_text(), mac), mac);
    if let Err(reason) = userkeys::fit(&ask.id, &key) {
        say(ask.tried.clone(), format!("{}: {}", read_text, reason));
        rebuild_settings(state);
        return true;
    }
    let owner = keys.owner_of(&key, &ask.id);
    let may_take = match &owner {
        None => true,
        Some(o) if o.starts_with("own ") => {
            say(ask.tried.clone(), format!("{} is your own entry in config.json.", read_text));
            rebuild_settings(state);
            return true;
        }
        Some(o) if o == "key_prefix" => {
            say(ask.tried.clone(), format!("{} is the prefix key.", read_text));
            rebuild_settings(state);
            return true;
        }
        Some(_) => ask.tried.as_deref() == Some(file_text.as_str()),
    };
    if !may_take {
        let label = label_of(owner.as_deref().unwrap_or(""));
        say(Some(file_text.clone()), format!("{} is {}. Press it again to take it.", read_text, label));
        rebuild_settings(state);
        return true;
    }
    write(state, |root| userkeys::edit(root, &ask.id, Some(&file_text)));
    ASK.with(|a| *a.borrow_mut() = None);
    if let Some(note) = userkeys::note(&key) {
        toast(state, &note, 3000);
    }
    rebuild_settings(state);
    true
}

fn write(state: &Rc<RefCell<State>>, f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
    let path = config_dir_path().join("config.json");
    let mut root = match config::read_json_or_empty(&path) {
        Ok(v) => v,
        Err(e) => {
            toast(state, &format!("cannot read config: {}", e), 3000);
            return;
        }
    };
    f(&mut root);
    if let Some(dir) = path.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            toast(state, &format!("cannot create config folder: {}", e), 3000);
            return;
        }
    }
    let text = match serde_json::to_string_pretty(&serde_json::Value::Object(root)) {
        Ok(t) => t + "\n",
        Err(e) => {
            toast(state, &format!("cannot write config: {}", e), 3000);
            return;
        }
    };
    if let Err(e) = config::write_private(&path, &text) {
        toast(state, &format!("cannot write config: {}", e), 3000);
        return;
    }
    reload::reload_config(state);
}

pub(crate) fn settings_closed() {
    ASK.with(|a| *a.borrow_mut() = None);
}

pub(crate) fn settings_press(state: &Rc<RefCell<State>>, keyval: gdk::Key, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> bool {
    settings_key(state, &press_of(keyval, ctrl, shift, alt, cmd))
}

pub(crate) fn greet(state: &Rc<RefCell<State>>) {
    if let Some(msg) = wrong_message(&current()) {
        let st = state.clone();
        crate::timers::timeout_add_local_once(Duration::from_millis(2500), move || {
            toast(&st, &msg, 5000);
        });
    }
}

pub(crate) struct Line {
    pub id: String,
    pub group: String,
    pub label: String,
    pub caps: Vec<Vec<String>>,
    pub mine: bool,
    pub says: String,
    pub wrong: bool,
}

pub(crate) fn lines(query: &str) -> Vec<Line> {
    let mac = crate::os::is_mac();
    let keys = current();
    let mut out = Vec::new();
    for row in keymap::all() {
        if row.id == "plain-english" {
            continue;
        }
        let caps = keymap::caps(&keymap::keys_for(&row.id, mac), mac);
        let says = keys.problems.iter()
            .filter(|p| p.place == row.id)
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let wrong = keys.problems.iter().any(|p| p.place == row.id && p.wrong);
        out.push(Line {
            id: row.id.clone(),
            group: row.group.clone(),
            label: row.label.clone(),
            caps,
            mine: keys.mine.contains(&row.id),
            says,
            wrong,
        });
    }
    let key_set = KEY_SET.with(|s| s.borrow().clone());
    let prefix_text = PREFIX_TEXT.with(|p| p.borrow().clone());
    let names = PROFILES.with(|p| p.borrow().clone());
    push_named_lines(&mut out, &keys, &names, "profile:", "Start ", "Profiles", &prefix_text, mac);
    let ws_names = WORKSPACES.with(|w| w.borrow().clone());
    push_named_lines(&mut out, &keys, &ws_names, "workspace:", "Open workspace ", "Workspaces", &prefix_text, mac);
    if key_set == "tmux" || !prefix_text.is_empty() {
        let says = keys.problems.iter()
            .filter(|p| p.place == "key_prefix")
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let wrong = keys.problems.iter().any(|p| p.place == "key_prefix" && p.wrong);
        let caps = keymap::caps(&keymap::pretty(&prefix_text, mac), mac);
        out.push(Line {
            id: "key_prefix".to_string(),
            group: "Prefix key".to_string(),
            label: "Prefix key".to_string(),
            caps,
            mine: prefix_text != "Ctrl+B",
            says,
            wrong,
        });
    }
    for entry in keys.own.iter() {
        let label = own_label(&entry.what);
        let text = entry.keys.iter().map(|k| k.text(&prefix_text, mac)).collect::<Vec<_>>().join(" or ");
        let caps = keymap::caps(&text, mac);
        let place = format!("own {}", entry.n);
        let says = keys.problems.iter()
            .filter(|p| p.place == place)
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let wrong = keys.problems.iter().any(|p| p.place == place && p.wrong);
        out.push(Line {
            id: place,
            group: "Your own entries".to_string(),
            label,
            caps,
            mine: true,
            says,
            wrong,
        });
    }
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return out;
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    out.into_iter().filter(|line| {
        let hay = format!("{} {} {} {}", line.label, line.group, line.id,
            line.caps.iter().flatten().cloned().collect::<Vec<_>>().join(" ")).to_lowercase();
        words.iter().all(|w| hay.contains(w))
    }).collect()
}

#[allow(clippy::too_many_arguments)]
fn push_named_lines(
    out: &mut Vec<Line>,
    keys: &userkeys::Keys,
    names: &[String],
    id_prefix: &str,
    label_prefix: &str,
    group: &str,
    prefix_text: &str,
    mac: bool,
) {
    for name in names {
        let id = format!("{}{}", id_prefix, name);
        let text = keys.actions.iter()
            .find(|(aid, _)| aid == &id)
            .map(|(_, list)| {
                list.iter()
                    .map(|k| k.text(prefix_text, mac))
                    .collect::<Vec<_>>()
                    .join(" or ")
            })
            .unwrap_or_default();
        let caps = if text.is_empty() { Vec::new() } else { keymap::caps(&text, mac) };
        let says = keys.problems.iter()
            .filter(|p| p.place == id)
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let wrong = keys.problems.iter().any(|p| p.place == id && p.wrong);
        out.push(Line {
            id: id.clone(),
            group: group.to_string(),
            label: format!("{}{}", label_prefix, name),
            caps,
            mine: keys.mine.contains(&id),
            says,
            wrong,
        });
    }
}

fn no_row(problems: &[userkeys::Problem], ids: &[String]) -> Vec<String> {
    problems
        .iter()
        .filter(|p| p.wrong && !ids.iter().any(|id| id == &p.place))
        .map(|p| format!("{}: {}", p.place, p.text))
        .collect()
}

/// Wrong entries that belong to no row of the Keys page.
pub(crate) fn homeless() -> Vec<String> {
    let ids: Vec<String> = lines("").into_iter().map(|l| l.id).collect();
    no_row(&current().problems, &ids)
}

pub(crate) fn as_text() -> String {
    let mac = crate::os::is_mac();
    let keys = current();
    let mut out = String::new();
    let mut last_group = String::new();
    for row in keymap::all() {
        if row.id == "plain-english" {
            continue;
        }
        if row.group != last_group {
            if !last_group.is_empty() {
                out.push('\n');
            }
            out.push_str(&row.group);
            out.push('\n');
            last_group = row.group.to_string();
        }
        let text = keys.actions.iter()
            .find(|(id, _)| id == &row.id)
            .map(|(_, list)| {
                if list.is_empty() {
                    "(no key)".to_string()
                } else {
                    list.iter()
                        .map(|k| keymap::pretty(&k.text(&keys.prefix_text(), mac), mac))
                        .collect::<Vec<_>>()
                        .join(" or ")
                }
            })
            .unwrap_or_else(|| "(no key)".to_string());
        let star = if keys.mine.contains(&row.id) { " *" } else { "" };
        out.push_str(&format!("  {:<40} {}{}\n", row.label, text, star));
    }
    let names = PROFILES.with(|p| p.borrow().clone());
    push_named_text(&mut out, &keys, &names, "profile:", "Start ", "Profiles", mac);
    let ws_names = WORKSPACES.with(|w| w.borrow().clone());
    push_named_text(&mut out, &keys, &ws_names, "workspace:", "Open workspace ", "Workspaces", mac);
    let key_set = KEY_SET.with(|s| s.borrow().clone());
    let prefix_text = PREFIX_TEXT.with(|p| p.borrow().clone());
    if key_set == "tmux" || !prefix_text.is_empty() {
        out.push_str("\nPrefix key\n");
        out.push_str(&format!("  {:<40} {}\n", "Prefix key", keymap::pretty(&prefix_text, mac)));
    }
    if !keys.own.is_empty() {
        out.push_str("\nYour own entries\n");
        for entry in keys.own.iter() {
            let label = own_label(&entry.what);
            let text = entry.keys.iter()
                .map(|k| keymap::pretty(&k.text(&prefix_text, mac), mac))
                .collect::<Vec<_>>()
                .join(" or ");
            out.push_str(&format!("  {:<40} {}\n", format!("{} {}", entry.n, label), text));
        }
    }
    let mut problems = keys.problems.iter().collect::<Vec<_>>();
    problems.sort_by(|a, b| a.place.cmp(&b.place));
    for p in problems {
        let kind = if p.wrong { "wrong" } else { "note " };
        out.push_str(&format!("{}  {}: {}\n", kind, p.place, p.text));
    }
    out
}

fn push_named_text(
    out: &mut String,
    keys: &userkeys::Keys,
    names: &[String],
    id_prefix: &str,
    label_prefix: &str,
    group: &str,
    mac: bool,
) {
    if names.is_empty() {
        return;
    }
    out.push('\n');
    out.push_str(group);
    out.push('\n');
    for name in names {
        let id = format!("{}{}", id_prefix, name);
        let text = keys.actions.iter()
            .find(|(aid, _)| aid == &id)
            .map(|(_, list)| {
                if list.is_empty() {
                    "(no key)".to_string()
                } else {
                    list.iter()
                        .map(|k| keymap::pretty(&k.text(&keys.prefix_text(), mac), mac))
                        .collect::<Vec<_>>()
                        .join(" or ")
                }
            })
            .unwrap_or_else(|| "(no key)".to_string());
        let star = if keys.mine.contains(&id) { " *" } else { "" };
        out.push_str(&format!("  {:<40} {}{}\n", format!("{}{}", label_prefix, name), text, star));
    }
}

pub(crate) fn wrong_count() -> usize {
    current().problems.iter().filter(|p| p.wrong).count()
}

pub(crate) fn state_line() -> String {
    let keys = current();
    let key_set = KEY_SET.with(|s| s.borrow().clone());
    let prefix = keys.prefix_text();
    let prefix = if prefix.is_empty() { "-".to_string() } else { prefix };
    let waiting = WAIT.get() != 0;
    let sign = SIGN.with(|s| s.borrow().as_ref().is_some_and(|l| l.is_visible()));
    let mine = if keys.mine.is_empty() {
        "-".to_string()
    } else {
        keys.mine.iter().cloned().collect::<Vec<_>>().join(",")
    };
    let ask = ASK.with(|a| a.borrow().as_ref().map(|x| x.id.clone()).unwrap_or_else(|| "-".to_string()));
    let says = ASK.with(|a| a.borrow().as_ref().map(|x| x.says.clone()).unwrap_or_default());
    format!(
        "USERKEYS set={} prefix={} waiting={} sign={} mine={} own={} wrong={} ask={} says=\"{}\"",
        key_set, prefix, waiting, sign, mine, keys.own.len(), wrong_count(), ask, says
    )
}

fn keyval_of(name: &str, ch: Option<char>) -> Option<gdk::Key> {
    if let Some(c) = ch {
        let v = gdk::unicode_to_keyval(c as u32);
        if v != 0 {
            return Some(unsafe { gtk4::glib::translate::from_glib(v) });
        }
    }
    let lower = name.to_ascii_lowercase();
    let gdk_name: String = match lower.as_str() {
        "esc" => "Escape".to_string(),
        "pageup" => "Page_Up".to_string(),
        "pagedown" => "Page_Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "space" => "space".to_string(),
        "enter" => "Return".to_string(),
        "tab" => "Tab".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" => "Delete".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "insert" => "Insert".to_string(),
        _ => {
            if let Some(rest) = lower.strip_prefix('f') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    format!("F{}", rest)
                } else {
                    return gdk::Key::from_name(name);
                }
            } else {
                return gdk::Key::from_name(name);
            }
        }
    };
    gdk::Key::from_name(&gdk_name)
}

/// Scripted test helper: parse a key text and run it as a press.
pub(crate) fn hit(state: &Rc<RefCell<State>>, text: &str) -> String {
    let key = match userkeys::parse_key(text) {
        Ok(k) => k,
        Err(e) => return format!("bad key: {}", e),
    };
    let ch = if key.key.chars().count() == 1 {
        match key.key.chars().next() {
            Some(c) => {
                if key.shift && c.is_ascii_alphabetic() { Some(c.to_ascii_uppercase()) } else { Some(c) }
            }
            None => None,
        }
    } else {
        None
    };
    let p = userkeys::Press {
        ctrl: key.ctrl,
        shift: key.shift,
        alt: key.alt,
        cmd: key.cmd,
        name: key.key.clone(),
        ch,
    };
    if state.borrow().settings.is_open() {
        settings_key(state, &p);
        return "settings".to_string();
    }
    if textglue::copy_open(state) {
        if let Some(keyval) = keyval_of(&p.name, p.ch) {
            if textglue::copy_key(state, keyval, p.ctrl, p.shift, p.alt, p.cmd) {
                return "Copy".to_string();
            }
        }
    }
    match press(state, &p) {
        Use::Done => "Done".to_string(),
        Use::Shell => "Shell".to_string(),
        Use::Go => {
            let keys = current();
            if let Some(hit) = keys.find(&p, false) {
                if let userkeys::Hit::Action { id, digit, .. } = hit {
                    run_action(state, &id, digit, coach::Via::Key);
                    return format!("Go -> {}", id);
                }
            }
            "Go -> none".to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_with(keys: serde_json::Value, set: &str, prefix: &str) -> config::Config {
        let mut cfg = config::Config::default();
        cfg.keys = keys;
        cfg.key_set = set.to_string();
        cfg.key_prefix = prefix.to_string();
        cfg
    }

    #[test]
    fn load_and_lines() {
        let cfg = cfg_with(serde_json::json!({"zen": "Ctrl+Alt+Z"}), "vaanam", "Ctrl+B");
        load(&cfg);
        let all = lines("");
        assert!(all.iter().any(|l| l.id == "zen" && l.mine));
        let zen = lines("zen");
        assert_eq!(zen.len(), 1);
        assert_eq!(zen[0].id, "zen");
        assert!(zen[0].caps.iter().flatten().any(|c| c.contains("Alt")));
    }

    #[test]
    fn as_text_has_groups_and_problems() {
        let cfg = cfg_with(serde_json::json!({"zen": "Ctrl+Alt+Z", "nope": "Ctrl+Q"}), "vaanam", "Ctrl+B");
        load(&cfg);
        let text = as_text();
        assert!(text.contains("Zen mode"));
        assert!(text.contains("wrong  nope:"));
    }

    #[test]
    fn opens_link_default_and_changed() {
        let cfg = cfg_with(serde_json::json!({}), "vaanam", "Ctrl+B");
        load(&cfg);
        let mac = crate::os::is_mac();
        assert_eq!(opens_link(true, false, false, false), !mac);
        assert_eq!(opens_link(false, false, false, true), mac);
        let cfg2 = cfg_with(serde_json::json!({"open-link": "Alt+Click"}), "vaanam", "Ctrl+B");
        load(&cfg2);
        assert!(opens_link(false, false, true, false));
        assert!(!opens_link(true, false, false, false));
    }

    #[test]
    fn state_line_reports_set_and_prefix() {
        let cfg = cfg_with(serde_json::json!({}), "tmux", "Ctrl+A");
        load(&cfg);
        let line = state_line();
        assert!(line.contains("set=tmux"));
        assert!(line.contains("prefix=Ctrl+A"));
        assert!(line.contains("waiting=false"));
    }

    #[test]
    fn wrong_count_counts_only_wrong() {
        let cfg = cfg_with(serde_json::json!({"zen": "Ctrl+Alt+Z", "nope": "Ctrl+Q"}), "vaanam", "Ctrl+B");
        load(&cfg);
        assert_eq!(wrong_count(), 1);
    }

    #[test]
    fn lines_filter_is_case_insensitive() {
        let cfg = cfg_with(serde_json::json!({}), "vaanam", "Ctrl+B");
        load(&cfg);
        let found = lines("ZEN");
        assert!(found.iter().any(|l| l.id == "zen"));
        let none = lines("zzzznotfound");
        assert!(none.is_empty());
    }

    #[test]
    fn wrong_message_counts() {
        let cfg = cfg_with(serde_json::json!({}), "vaanam", "Ctrl+B");
        load(&cfg);
        assert_eq!(wrong_message(&current()), None);
        let cfg1 = cfg_with(serde_json::json!({"nope": "Ctrl+Q"}), "vaanam", "Ctrl+B");
        load(&cfg1);
        let one = wrong_message(&current()).unwrap_or_default();
        assert!(one.contains("nope"));
        assert!(!one.contains("MORE"));
        let cfg2 = cfg_with(serde_json::json!({"nope": "Ctrl+Q", "zen": "Foo+Z"}), "vaanam", "Ctrl+B");
        load(&cfg2);
        let two = wrong_message(&current()).unwrap_or_default();
        assert!(two.contains("AND 1 MORE"));
    }

    #[test]
    fn as_text_has_own_entry() {
        let cfg = cfg_with(
            serde_json::json!({"own": [{"key": "Ctrl+Alt+G", "text": "echo hi"}]}),
            "vaanam",
            "Ctrl+B",
        );
        load(&cfg);
        let text = as_text();
        assert!(text.contains("Your own entries"));
        assert!(text.contains("echo hi"));
    }

    #[test]
    fn no_row_keeps_only_wrong_unknown_places() {
        let problems = vec![
            userkeys::Problem {
                place: "zen".to_string(),
                text: "bad".to_string(),
                wrong: true,
            },
            userkeys::Problem {
                place: "hud".to_string(),
                text: "no such action".to_string(),
                wrong: true,
            },
            userkeys::Problem {
                place: "zen".to_string(),
                text: "just a note".to_string(),
                wrong: false,
            },
        ];
        let ids = vec!["zen".to_string()];
        assert_eq!(no_row(&problems, &ids), vec!["hud: no such action".to_string()]);
    }

    #[test]
    fn own_label_text_and_send() {
        assert_eq!(own_label(&userkeys::What::Text("echo hi".to_string())), "echo hi");
        assert_eq!(own_label(&userkeys::What::Send(vec![27])), "sends an escape code");
    }

    #[test]
    fn keyval_of_maps_chars_and_names() {
        assert_eq!(keyval_of("[", Some('[')), gdk::Key::from_name("bracketleft"));
        assert_eq!(keyval_of("esc", None), gdk::Key::from_name("Escape"));
        assert_eq!(keyval_of("left", None), gdk::Key::from_name("Left"));
        assert_eq!(keyval_of("f6", None), gdk::Key::from_name("F6"));
        assert_eq!(keyval_of("pageup", None), gdk::Key::from_name("Page_Up"));
        assert_eq!(keyval_of("enter", None), gdk::Key::from_name("Return"));
    }

    #[test]
    fn with_profiles_adds_rows() {
        let rows = keymap::rows(false);
        let n = rows.len();
        let names = vec!["Work".to_string()];
        let out = with_profiles(rows, &names);
        assert_eq!(out.len(), n + 1);
        let last = out.last().unwrap();
        assert_eq!(last.id, "profile:Work");
        assert_eq!(last.label, "Start Work");
        assert!(last.keys.is_empty());
    }

    #[test]
    fn profile_key_resolves() {
        let mac = false;
        let rows = with_profiles(keymap::rows(mac), &["Work".to_string()]);
        let user = serde_json::json!({"profile:Work": "Ctrl+Alt+1"});
        let keys = userkeys::resolve(&rows, &user, "vaanam", "Ctrl+B", mac);
        let p = userkeys::Press {
            ctrl: true,
            shift: false,
            alt: true,
            cmd: false,
            name: "1".to_string(),
            ch: Some('1'),
        };
        match keys.find(&p, false) {
            Some(userkeys::Hit::Action { id, .. }) => assert_eq!(id, "profile:Work"),
            other => panic!("expected action hit, got {:?}", other),
        }
        assert!(keys.problems.iter().all(|pr| !pr.wrong));
    }

    #[test]
    fn unknown_profile_key_gives_problem() {
        let mac = false;
        let rows = with_profiles(keymap::rows(mac), &["Work".to_string()]);
        let user = serde_json::json!({"profile:Nope": "Ctrl+Alt+2"});
        let keys = userkeys::resolve(&rows, &user, "vaanam", "Ctrl+B", mac);
        assert!(keys.problems.iter().any(|p| p.wrong && p.text == "no action has this name"));
    }

    #[test]
    fn workspace_key_resolves() {
        let mac = false;
        let rows = with_workspaces(keymap::rows(mac), &["duo".to_string()]);
        let user = serde_json::json!({"workspace:duo": "Ctrl+Alt+2"});
        let keys = userkeys::resolve(&rows, &user, "vaanam", "Ctrl+B", mac);
        let p = userkeys::Press {
            ctrl: true,
            shift: false,
            alt: true,
            cmd: false,
            name: "2".to_string(),
            ch: Some('2'),
        };
        match keys.find(&p, false) {
            Some(userkeys::Hit::Action { id, .. }) => assert_eq!(id, "workspace:duo"),
            other => panic!("expected action hit, got {:?}", other),
        }
        assert!(keys.problems.iter().all(|pr| !pr.wrong));
    }

    #[test]
    fn unknown_workspace_key_gives_problem() {
        let mac = false;
        let rows = with_workspaces(keymap::rows(mac), &["duo".to_string()]);
        let user = serde_json::json!({"workspace:Nope": "Ctrl+Alt+2"});
        let keys = userkeys::resolve(&rows, &user, "vaanam", "Ctrl+B", mac);
        assert!(keys.problems.iter().any(|p| p.wrong && p.text == "no action has this name"));
    }
}
