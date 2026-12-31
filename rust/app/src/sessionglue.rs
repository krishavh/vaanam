//! Files of the window: session save and restore, first-run hint, data folders.
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn focus_data_dir() -> PathBuf {
    let base = match std::env::var("XDG_DATA_HOME") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            PathBuf::from(home).join(".local").join("share")
        }
    };
    base.join("vaanam")
}

pub(crate) fn config_dir_path() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_CONFIG_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("XDG_CONFIG_HOME") {
        if !v.is_empty() {
            return PathBuf::from(v).join("vaanam");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    PathBuf::from(home).join(".config").join("vaanam")
}

pub(crate) fn session_path() -> PathBuf {
    config_dir_path().join("session.json")
}

pub(crate) fn first_run_marker() -> PathBuf {
    config_dir_path().join(".first-run-done")
}

pub(crate) fn config_file_exists() -> bool {
    config_dir_path().join("config.json").is_file()
}

pub(crate) fn session_save_allowed(opts: &Opts, cfg: &config::Config) -> bool {
    if crate::quick::is_quick() {
        return false;
    }
    match std::env::var("VAANAM_RESTORE").ok().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => {
            let blocking = opts.exec.is_some()
                || opts.script.is_some()
                || opts.self_test
                || opts.seconds.is_some()
                || opts.shot.is_some()
                || opts.cwd.is_some()
                || opts.take.is_some()
                || opts.workspace.is_some()
                || opts.profile.is_some();
            cfg.restore_session && !blocking
        }
    }
}

/// One window owns session.json: a second one started from the menu copied all tabs and then wrote
/// over the file of the first. Returns the lock, and true when another window has it. A folder that
/// knows no locks (some network homes) counts as free.
pub(crate) fn lock_session(path: &std::path::Path) -> (Option<std::fs::File>, bool) {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let lock = path.with_extension("lock");
    let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(lock) else {
        return (None, false);
    };
    // SAFETY: flock on a descriptor that `f` keeps open.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return (Some(f), false);
    }
    let other = std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock;
    (None, other)
}

/// True when this window may write session.json. A second window takes the file over when the first
/// one closed: the last window that is open is the one that comes back.
pub(crate) fn owns_session(state: &Rc<RefCell<State>>) -> bool {
    let s = state.borrow();
    if !s.session_save_ok.get() && s.session_waits.get() {
        if let (Some(f), false) = lock_session(&session_path()) {
            *s.session_lock.borrow_mut() = Some(f);
            s.session_save_ok.set(true);
            s.session_waits.set(false);
        }
    }
    s.session_save_ok.get()
}

pub(crate) fn session_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn fill_pane_scrollback(
    layout: &mut session::Layout,
    texts: &[Option<String>],
    idx: &mut usize,
) {
    match layout {
        session::Layout::Pane { scrollback, .. } => {
            if let Some(t) = texts.get(*idx) {
                *scrollback = t.clone();
            }
            *idx += 1;
        }
        session::Layout::Split { first, second, .. } => {
            fill_pane_scrollback(first, texts, idx);
            fill_pane_scrollback(second, texts, idx);
        }
    }
}

pub(crate) fn build_session(state: &Rc<RefCell<State>>) -> session::Session {
    let (tabs, active_tab, width, height, maximized, theme, font_scale, restore_sb, restore_lines) = {
        let s = state.borrow();
        let restore_sb = s.cfg.restore_scrollback;
        let restore_lines = s.cfg.restore_lines;
        let mut tabs: Vec<session::TabState> = Vec::new();
        for t in s.tabs.iter() {
            tabs.push(tab_state(t, restore_sb, restore_lines));
        }
        let active_tab = s
            .tabs
            .iter()
            .position(|t| t.id == s.active_id)
            .unwrap_or(0);
        let width = s.window.default_width();
        let height = s.window.default_height();
        let maximized = s.window.is_maximized();
        let theme = s.theme.name.to_string();
        let font_scale = s.font_scale;
        (
            tabs,
            active_tab,
            width,
            height,
            maximized,
            theme,
            font_scale,
            restore_sb,
            restore_lines,
        )
    };
    let _ = (restore_sb, restore_lines);
    session::Session {
        version: 2,
        tabs,
        active_tab,
        width: Some(width),
        height: Some(height),
        maximized,
        theme: Some(theme),
        font_scale: Some(font_scale),
        saved_at: session_now_secs(),
        pids: shell_pids(state),
    }
}

pub(crate) fn kept_text(term: &Rc<Term>, lines: usize) -> Option<String> {
    let raw = term.history_text(lines);
    if raw.trim().is_empty() {
        return None;
    }
    let cleaned = session::strip_restored(&raw);
    let trimmed = session::trim_scrollback(&cleaned, lines, 65536);
    if trimmed.is_empty() {
        None
    } else {
        Some(session::redact_scrollback(&trimmed))
    }
}

pub(crate) fn tab_state(t: &Tab, with_text: bool, lines: usize) -> session::TabState {
    let mut layout = t.panes.layout();
    let texts: Vec<Option<String>> = if with_text {
        t.panes
            .terms()
            .iter()
            .map(|term| kept_text(term, lines))
            .collect()
    } else {
        Vec::new()
    };
    let mut idx = 0usize;
    fill_pane_scrollback(&mut layout, &texts, &mut idx);
    let active_pane = t.panes.active_index();
    let looks: Vec<session::PaneLook> = t
        .panes
        .terms()
        .iter()
        .map(|term| colourglue::look_of(term))
        .collect();
    let looks = if looks
        .iter()
        .all(|l| l.profile.is_none() && l.colours.is_none())
    {
        Vec::new()
    } else {
        looks
    };
    session::TabState {
        layout,
        active_pane,
        name: t.name.clone(),
        looks,
    }
}

pub(crate) fn shell_pids(state: &Rc<RefCell<State>>) -> Vec<Vec<i32>> {
    state.borrow().tabs.iter().map(|t| t.panes.terms().iter().map(|p| p.pid()).collect()).collect()
}

pub(crate) fn save_session(state: &Rc<RefCell<State>>) {
    let sess = build_session(state);
    let text = session::to_json(&sess);
    let path = session_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match session::save_atomic(&path, &text) {
        Ok(()) => {
            let bytes = text.len();
            let s = state.borrow();
            *s.session_last_text.borrow_mut() = text;
            s.session_last_bytes.set(bytes);
        }
        Err(e) => {
            eprintln!("vaanam-rs: save session: {}", e);
        }
    }
}

pub(crate) fn session_text_without_saved_at(text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.remove("saved_at");
            }
            serde_json::to_string(&v).unwrap_or_else(|_| text.to_string())
        }
        Err(_) => text.to_string(),
    }
}

pub(crate) fn session_changed(state: &Rc<RefCell<State>>) -> bool {
    let sess = build_session(state);
    let text = session::to_json(&sess);
    let new_cmp = session_text_without_saved_at(&text);
    let s = state.borrow();
    let last = s.session_last_text.borrow();
    if last.is_empty() {
        return true;
    }
    session_text_without_saved_at(&last) != new_cmp
}

pub(crate) fn session_timer_tick(state: &Rc<RefCell<State>>) {
    if !owns_session(state) {
        return;
    }
    if !session_changed(state) {
        return;
    }
    save_session(state);
}

pub(crate) fn schedule_session_timer(state: &Rc<RefCell<State>>) {
    let st = state.clone();
    // A new or closed pane is saved within 3 seconds, the text of the panes once a minute.
    let mut round = 0u32;
    let mut known: Vec<Vec<i32>> = Vec::new();
    crate::timers::timeout_add_local(Duration::from_secs(3), move || {
        round += 1;
        let pids = shell_pids(&st);
        if round % 20 == 0 || (pids != known && pids.iter().flatten().all(|p| *p > 0)) {
            known = pids;
            session_timer_tick(&st);
        }
        glib::ControlFlow::Continue
    });
}

pub(crate) fn pane_texts_from_layout(layout: &session::Layout) -> Vec<Option<String>> {
    let mut out = Vec::new();
    collect_pane_texts(layout, &mut out);
    out
}

pub(crate) fn collect_pane_texts(layout: &session::Layout, out: &mut Vec<Option<String>>) {
    match layout {
        session::Layout::Pane { scrollback, .. } => out.push(scrollback.clone()),
        session::Layout::Split { first, second, .. } => {
            collect_pane_texts(first, out);
            collect_pane_texts(second, out);
        }
    }
}

pub(crate) fn pane_cwds_from_layout(layout: &session::Layout) -> Vec<Option<String>> {
    let mut out = Vec::new();
    collect_pane_cwds(layout, &mut out);
    out
}

pub(crate) fn collect_pane_cwds(layout: &session::Layout, out: &mut Vec<Option<String>>) {
    match layout {
        session::Layout::Pane { cwd, .. } => out.push(cwd.clone()),
        session::Layout::Split { first, second, .. } => {
            collect_pane_cwds(first, out);
            collect_pane_cwds(second, out);
        }
    }
}

/// A shell that a dead window left behind: its pid and its terminal.
pub(crate) type Held = (i32, std::os::fd::OwnedFd);

pub(crate) fn restore_tab(
    state: &Rc<RefCell<State>>,
    tab: &session::TabState,
    saved_at: i64,
    now: i64,
    pids: &[i32],
    held: &mut Vec<Held>,
) -> Option<usize> {
    let steps = tab.layout.build_steps();
    let cwds = pane_cwds_from_layout(&tab.layout);
    let texts = pane_texts_from_layout(&tab.layout);
    let restore_sb = state.borrow().cfg.restore_scrollback;
    let banner = session::restore_banner(saved_at, now);
    let mut take = |i: usize| {
        let pid = pids.get(i)?;
        let at = held.iter().position(|(p, _)| p == pid)?;
        Some(held.remove(at))
    };
    let first_cwd = cwds
        .first()
        .and_then(|c| c.clone())
        .filter(|d| crate::disk::is_dir(d));
    let first_text = if restore_sb {
        texts.first().and_then(|t| t.clone())
    } else {
        None
    };
    colourglue::next_look(state, tab.looks.get(0));
    let tab_id = add_tab_restored(
        state,
        first_cwd.as_deref(),
        None,
        first_text.as_deref(),
        Some(&banner),
        take(0),
    );
    if let Some(name) = &tab.name {
        let sv = state.borrow().strip_view.clone();
        sv.set_name(tab_id, Some(name));
        let mut s = state.borrow_mut();
        if let Some(t) = s.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.name = Some(name.clone());
        }
    }
    let panes = {
        let s = state.borrow();
        match find_tab_index(&s, tab_id) {
            Some(i) => s.tabs[i].panes.clone(),
            None => return Some(tab_id),
        }
    };
    for (step_i, (idx, vertical, ratio)) in steps.iter().enumerate() {
        let pane_index = step_i + 1;
        let cwd = cwds
            .get(pane_index)
            .and_then(|c| c.clone())
            .filter(|d| crate::disk::is_dir(d));
        let text = if restore_sb {
            texts.get(pane_index).and_then(|t| t.clone())
        } else {
            None
        };
        colourglue::next_look(state, tab.looks.get(pane_index));
        let term = make_term_restored(
            state,
            cwd.as_deref(),
            None,
            text.as_deref(),
            Some(&banner),
            take(pane_index),
        );
        wire_term(state, &term);
        panes.split_at(*idx, *vertical, term, *ratio);
    }
    panes.set_active_index(tab.active_pane);
    Some(tab_id)
}

fn hint_key(id: &str, mac: bool, default_text: &str) -> String {
    let keys = crate::userkeysglue::current();
    let changed = keys.changed.iter().any(|s| s == id);
    if changed {
        let k = crate::keymap::first_key(id, mac);
        let p = crate::keymap::pretty(&k, mac);
        if p.is_empty() {
            String::new()
        } else {
            p
        }
    } else {
        default_text.to_string()
    }
}

pub(crate) fn first_run_hint_text() -> String {
    let mac = crate::os::is_mac();
    let shortcuts_default = if mac { "\u{2318}/" } else { "F1" };
    let palette_default = if mac { "\u{2318}K" } else { "CTRL+SHIFT+P" };
    let shortcuts = hint_key("shortcuts", mac, shortcuts_default);
    let palette = hint_key("palette", mac, palette_default);
    let shortcuts_part = if shortcuts.is_empty() {
        "SHORTCUTS".to_string()
    } else {
        format!("{}  \u{00b7}  SHORTCUTS", shortcuts)
    };
    let palette_part = if palette.is_empty() {
        "EVERYTHING ELSE".to_string()
    } else {
        format!("{}  \u{00b7}  EVERYTHING ELSE", palette)
    };
    format!("{}      {}", shortcuts_part, palette_part)
}

pub(crate) fn schedule_first_run_hint(state: &Rc<RefCell<State>>) {
    let st = state.clone();
    crate::timers::timeout_add_local_once(Duration::from_millis(2500), move || {
        let text = first_run_hint_text();
        toast(&st, &text, 2500);
        let marker = first_run_marker();
        if let Some(dir) = marker.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&marker, b"");
        let st2 = st.clone();
        crate::timers::timeout_add_local_once(Duration::from_millis(4500), move || {
            let text2 = omarchysetup::hint().unwrap_or_else(first_run_hint_text);
            toast(&st2, &text2, 2500);
        });
    });
}
