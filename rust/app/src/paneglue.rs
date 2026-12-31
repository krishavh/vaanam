//! Pane and tab actions of the window: zoom, swap, move panes between tabs,
//! reopen closed tabs, find a tab, and script steps for panes.
//! Part of the window: works on the `State` of main.rs.

use super::*;
use std::cell::RefCell;
use std::rc::Rc;
use vte4::prelude::TerminalExt;

const TOAST_MS: u64 = 2500;

struct Closed {
    tab: session::TabState,
    place: usize,
    at: i64,
    pane: Option<(usize, crate::panetree::Spot)>,
}

thread_local! {
    static CLOSED: RefCell<Vec<Closed>> = RefCell::new(Vec::new());
    static SEEN: RefCell<Vec<usize>> = RefCell::new(Vec::new());
}

fn active_panes(state: &Rc<RefCell<State>>) -> Option<Rc<PaneTree>> {
    let s = state.borrow();
    let id = s.active_id;
    s.tabs.iter().find(|t| t.id == id).map(|t| t.panes.clone())
}

fn panes_of(state: &Rc<RefCell<State>>, tab_id: usize) -> Option<Rc<PaneTree>> {
    let s = state.borrow();
    s.tabs.iter().find(|t| t.id == tab_id).map(|t| t.panes.clone())
}

fn toast_only_one(state: &Rc<RefCell<State>>) {
    toast(state, "ONLY ONE PANE", TOAST_MS);
}

fn move_mood(state: &Rc<RefCell<State>>, term: &Rc<Term>, old_tab: usize, new_tab: usize) {
    if old_tab == new_tab {
        return;
    }
    let pid = term.pid();
    PANE_MOODS.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(v) = m.remove(&(old_tab, pid)) {
            m.insert((new_tab, pid), v);
        }
    });
    refresh_tab_mood(state, old_tab);
    refresh_tab_mood(state, new_tab);
}

fn move_tab_to(state: &Rc<RefCell<State>>, id: usize, place: usize) {
    let sv = state.borrow().strip_view.clone();
    sv.place(id, place);
}

pub(crate) fn remember_closed(state: &Rc<RefCell<State>>, id: usize) {
    let (with_text, lines) = {
        let s = state.borrow();
        (s.cfg.restore_scrollback, s.cfg.restore_lines)
    };
    let (tab_state, place) = {
        let s = state.borrow();
        let Some(idx) = find_tab_index(&s, id) else {
            return;
        };
        let t = &s.tabs[idx];
        (sessionglue::tab_state(t, with_text, lines), idx)
    };
    let at = session_now_secs();
    CLOSED.with(|c| {
        let mut v = c.borrow_mut();
        v.push(Closed {
            tab: tab_state,
            place,
            at,
            pane: None,
        });
        if v.len() > 10 {
            let drop = v.len() - 10;
            v.drain(0..drop);
        }
    });
}

pub(crate) fn remember_pane(state: &Rc<RefCell<State>>, panes: &Rc<PaneTree>, term: &Rc<Term>) {
    if panes.len() <= 1 {
        return;
    }
    let Some(spot) = panes.spot(term) else {
        return;
    };
    let (with_text, lines) = {
        let s = state.borrow();
        (s.cfg.restore_scrollback, s.cfg.restore_lines)
    };
    let text = if with_text {
        sessionglue::kept_text(term, lines)
    } else {
        None
    };
    let layout = session::Layout::Pane {
        cwd: term.base_dir(),
        title: Some(term.title()),
        scrollback: text,
    };
    let tab_state = session::TabState {
        layout,
        active_pane: 0,
        name: None,
        looks: vec![colourglue::look_of(term)],
    };
    let tab_id = panes.tab_id();
    let place = {
        let s = state.borrow();
        find_tab_index(&s, tab_id).unwrap_or(0)
    };
    let at = session_now_secs();
    CLOSED.with(|c| {
        let mut v = c.borrow_mut();
        v.push(Closed {
            tab: tab_state,
            place,
            at,
            pane: Some((tab_id, spot)),
        });
        if v.len() > 10 {
            let drop = v.len() - 10;
            v.drain(0..drop);
        }
    });
}

pub(crate) fn closed_count() -> usize {
    CLOSED.with(|c| c.borrow().len())
}

fn closed_kinds() -> String {
    CLOSED.with(|c| {
        let v = c.borrow();
        if v.is_empty() {
            return "-".to_string();
        }
        let parts: Vec<&str> = v
            .iter()
            .map(|c| if c.pane.is_some() { "pane" } else { "tab" })
            .collect();
        parts.join(",")
    })
}

fn pane_parts(tab: &session::TabState) -> (Option<String>, Option<String>) {
    match &tab.layout {
        session::Layout::Pane {
            cwd, scrollback, ..
        } => (cwd.clone(), scrollback.clone()),
        session::Layout::Split { .. } => (None, None),
    }
}

fn short_home(path: &str, home: &str) -> String {
    if home.is_empty() {
        return path.to_string();
    }
    if path == home {
        return "~".to_string();
    }
    if let Some(rest) = path.strip_prefix(home) {
        if rest.starts_with('/') {
            return format!("~{}", rest);
        }
    }
    path.to_string()
}

fn detail_text(n: usize, folder: &str, line: &str) -> String {
    let mut parts = vec![format!("tab {}", n)];
    if !folder.is_empty() {
        parts.push(folder.to_string());
    }
    if !line.is_empty() {
        parts.push(line.to_string());
    }
    parts.join("  \u{00b7}  ")
}

fn entry_title(name: Option<&str>, title: &str, panes: usize) -> String {
    match name {
        Some(n) if !n.is_empty() => {
            if panes > 1 {
                format!("{} \u{00b7} {}", n, title)
            } else {
                n.to_string()
            }
        }
        _ => title.to_string(),
    }
}

pub(crate) fn tab_entries(state: &Rc<RefCell<State>>) -> Vec<omni::Entry> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut out = Vec::new();
    let s = state.borrow();
    for (ti, t) in s.tabs.iter().enumerate() {
        let terms = t.panes.terms();
        let n = ti + 1;
        let count = terms.len();
        for (i, term) in terms.iter().enumerate() {
            let folder = match term.place() {
                crate::place::Place::Far(f) => crate::place::full(&f),
                _ => term
                    .cwd()
                    .map(|p| short_home(&p, &home))
                    .unwrap_or_default(),
            };
            let line = term
                .log()
                .running()
                .map(|r| r.line.clone())
                .unwrap_or_default();
            let redacted = session::redact_scrollback(&line);
            let line: String = redacted.chars().take(60).collect();
            let detail = detail_text(n, &folder, &line);
            let id = if count == 1 {
                format!("{}", t.id)
            } else {
                format!("{}:{}", t.id, i)
            };
            let title = entry_title(t.name.as_deref(), &term.title(), count);
            out.push(omni::Entry {
                what: omni::What::Tab,
                id,
                title,
                detail,
                t: 0,
                uses: 0,
            });
        }
    }
    out
}

fn seen(list: &mut Vec<usize>, id: usize) {
    if list.first() == Some(&id) {
        return;
    }
    list.retain(|x| *x != id);
    list.insert(0, id);
}

fn rank(seen: &[usize], current: usize, id: usize) -> i64 {
    if id == current {
        return 1;
    }
    match seen.iter().position(|x| *x == id) {
        Some(pos) => 1000 - pos as i64,
        None => 2,
    }
}

fn rank_pane(tab_rank: i64, active: bool) -> i64 {
    if active {
        tab_rank * 2 + 1
    } else {
        tab_rank * 2
    }
}

pub(crate) fn tick(state: &Rc<RefCell<State>>) {
    let (active_id, live_ids) = {
        let s = state.borrow();
        let live: Vec<usize> = s.tabs.iter().map(|t| t.id).collect();
        (s.active_id, live)
    };
    SEEN.with(|seen_cell| {
        let mut v = seen_cell.borrow_mut();
        v.retain(|id| live_ids.contains(id));
        seen(&mut v, active_id);
    });
    if let Some(panes) = panes_of(state, active_id) {
        panes.refresh_titles();
    }
}

fn parse_go(s: &str) -> Option<(usize, Option<usize>)> {
    let mut parts = s.split(':');
    let tab = parts.next()?.parse::<usize>().ok()?;
    let pane = match parts.next() {
        Some(p) => Some(p.parse::<usize>().ok()?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((tab, pane))
}

pub(crate) fn go(state: &Rc<RefCell<State>>, id: &str) -> bool {
    let Some((tab_id, pane_idx)) = parse_go(id) else {
        return false;
    };
    let exists = {
        let s = state.borrow();
        s.tabs.iter().any(|t| t.id == tab_id)
    };
    if !exists {
        toast(state, "THE TAB IS GONE", TOAST_MS);
        return true;
    }
    switch_to_tab(state, tab_id);
    if let Some(panes) = panes_of(state, tab_id) {
        if let Some(n) = pane_idx {
            if panes.is_zoomed() && panes.active_index() != n {
                panes.zoom();
            }
            panes.set_active_index(n);
        }
        panes.focus_active();
    }
    true
}

pub(crate) fn apply_look(state: &Rc<RefCell<State>>) {
    let (dim, titles) = {
        let s = state.borrow();
        (s.cfg.dim_panes, s.cfg.pane_titles)
    };
    let trees: Vec<Rc<PaneTree>> = {
        let s = state.borrow();
        s.tabs.iter().map(|t| t.panes.clone()).collect()
    };
    for p in trees {
        p.set_look(dim, titles);
    }
}

pub(crate) fn is_mine(id: &str) -> bool {
    matches!(
        id,
        "pane-zoom"
            | "pane-swap"
            | "pane-turn"
            | "pane-equal"
            | "pane-left"
            | "pane-right"
            | "pane-up"
            | "pane-down"
            | "pane-to-tab"
            | "pane-to-next-tab"
            | "reopen-tab"
            | "find-tab"
    )
}

pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if !is_mine(id) {
        return false;
    }
    println!("ACTION {}", id);
    match id {
        "pane-zoom" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            if panes.len() <= 1 {
                toast_only_one(state);
                return true;
            }
            let zoomed = panes.zoom();
            if zoomed {
                let titles = {
                    let s = state.borrow();
                    s.cfg.pane_titles
                };
                if !titles {
                    let mac = crate::os::is_mac();
                    let key = keymap::pretty(&keymap::first_key("pane-zoom", mac), mac);
                    let msg = format!("ZOOM  \u{00b7}  {} GOES BACK", key);
                    toast(state, &msg, TOAST_MS);
                }
            }
        }
        "pane-swap" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            if panes.len() <= 1 {
                toast_only_one(state);
            } else {
                panes.swap(1);
            }
        }
        "pane-turn" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            if panes.len() <= 1 {
                toast_only_one(state);
            } else {
                panes.turn();
            }
        }
        "pane-equal" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            if panes.len() <= 1 {
                toast_only_one(state);
            } else {
                panes.equalize();
            }
        }
        "pane-left" => {
            if let Some(panes) = active_panes(state) {
                panes.push(Dir::Left, 0.04);
            }
        }
        "pane-right" => {
            if let Some(panes) = active_panes(state) {
                panes.push(Dir::Right, 0.04);
            }
        }
        "pane-up" => {
            if let Some(panes) = active_panes(state) {
                panes.push(Dir::Up, 0.04);
            }
        }
        "pane-down" => {
            if let Some(panes) = active_panes(state) {
                panes.push(Dir::Down, 0.04);
            }
        }
        "pane-to-tab" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            if panes.len() <= 1 {
                toast_only_one(state);
                return true;
            }
            let term = panes.active();
            let old_tab = panes.tab_id();
            if !panes.take(&term) {
                toast_only_one(state);
                return true;
            }
            let new_tab = show_as_tab(state, &term);
            move_mood(state, &term, old_tab, new_tab);
            if let Some(new_panes) = panes_of(state, new_tab) {
                new_panes.focus_active();
            }
        }
        "pane-to-next-tab" => {
            let Some(panes) = active_panes(state) else {
                return true;
            };
            let cur_tab = panes.tab_id();
            let (n, target_id) = {
                let s = state.borrow();
                let Some(i) = s.tabs.iter().position(|t| t.id == cur_tab) else {
                    return true;
                };
                let n = s.tabs.len();
                if n <= 1 {
                    (n, None)
                } else {
                    (n, Some(s.tabs[(i + 1) % n].id))
                }
            };
            if n <= 1 {
                toast(state, "NO OTHER TAB", TOAST_MS);
                return true;
            }
            let target_id = match target_id {
                Some(id) => id,
                None => return true,
            };
            let term = panes.active();
            let only = panes.len() <= 1;
            let moved = if only {
                match panes.release() {
                    Some(t) => {
                        drop_tab(state, cur_tab);
                        Some(t)
                    }
                    None => None,
                }
            } else if panes.take(&term) {
                Some(term.clone())
            } else {
                None
            };
            let Some(term) = moved else {
                return true;
            };
            if let Some(target_panes) = panes_of(state, target_id) {
                target_panes.join(term.clone(), true);
                move_mood(state, &term, cur_tab, target_id);
                switch_to_tab(state, target_id);
                target_panes.focus_active();
            }
        }
        "reopen-tab" => {
            let closed = CLOSED.with(|c| c.borrow_mut().pop());
            let Some(c) = closed else {
                toast(state, "NO CLOSED TAB OR PANE", TOAST_MS);
                return true;
            };
            let now = session_now_secs();
            if let Some((tab_id, spot)) = c.pane.clone() {
                let exists = {
                    let s = state.borrow();
                    s.tabs.iter().any(|t| t.id == tab_id)
                };
                if exists {
                    switch_to_tab(state, tab_id);
                    let panes = panes_of(state, tab_id);
                    if let Some(panes) = panes {
                        let (cwd, text) = pane_parts(&c.tab);
                        let cwd = cwd.filter(|d| crate::disk::is_dir(d));
                        let banner = session::restore_banner(c.at, now);
                        colourglue::next_look(state, c.tab.looks.first());
                        let term = make_term_restored(
                            state,
                            cwd.as_deref(),
                            None,
                            text.as_deref(),
                            Some(&banner),
                            None,
                        );
                        wire_term(state, &term);
                        if !panes.put_back(&spot, term.clone()) {
                            panes.split(spot.vertical_divider, term);
                        }
                        apply_look(state);
                        panes.focus_active();
                    }
                    return true;
                }
            }
            let mut held: Vec<sessionglue::Held> = Vec::new();
            let id = restore_tab(state, &c.tab, c.at, now, &[], &mut held);
            if let Some(id) = id {
                move_tab_to(state, id, c.place);
                switch_to_tab(state, id);
                if let Some(panes) = panes_of(state, id) {
                    panes.focus_active();
                }
            }
        }
        "find-tab" => {
            let entries = tab_entries(state);
            let current = {
                let s = state.borrow();
                s.active_id
            };
            let seen_list = SEEN.with(|s| s.borrow().clone());
            let mut entries = entries;
            for e in &mut entries {
                let mut parts = e.id.split(':');
                let tab_id = parts
                    .next()
                    .and_then(|x| x.parse::<usize>().ok())
                    .unwrap_or(0);
                let pane_idx = parts.next().and_then(|x| x.parse::<usize>().ok());
                let active = match pane_idx {
                    Some(i) => panes_of(state, tab_id)
                        .map(|p| p.active_index() == i)
                        .unwrap_or(false),
                    None => true,
                };
                e.t = rank_pane(rank(&seen_list, current, tab_id), active);
            }
            let omni = state.borrow().omni.clone();
            if omni.is_open() {
                views::close_bar(state);
            } else {
                omni.open_tabs(entries, session_now_secs());
            }
        }
        _ => {}
    }
    true
}

pub(crate) fn script(state: &Rc<RefCell<State>>, step: &str) -> bool {
    match step {
        "sizes?" => {
            let Some(panes) = active_panes(state) else {
                println!("SIZES active=0 zoom=false");
                return true;
            };
            let terms = panes.terms();
            let mut parts = Vec::new();
            for (i, term) in terms.iter().enumerate() {
                let w = term.widget().column_count();
                let r = term.widget().row_count();
                parts.push(format!("{}={}x{}", i + 1, w, r));
            }
            let active = panes.active_index() + 1;
            let zoom = panes.is_zoomed();
            println!(
                "SIZES {} active={} zoom={}",
                parts.join(" "),
                active,
                zoom
            );
            true
        }
        "pids?" => {
            let s = state.borrow();
            let mut tabs = Vec::new();
            for t in s.tabs.iter() {
                let pids: Vec<String> = t
                    .panes
                    .terms()
                    .iter()
                    .map(|term| term.pid().to_string())
                    .collect();
                tabs.push(pids.join(" "));
            }
            println!("PIDS {}", tabs.join(" | "));
            true
        }
        "titles?" => {
            let texts = active_panes(state)
                .map(|p| p.title_texts())
                .unwrap_or_default();
            println!("PANETITLES {}", texts.join(" / "));
            true
        }
        "closed?" => {
            println!("CLOSED n={}", closed_count());
            true
        }
        "closed-kinds?" => {
            println!("CLOSEDKINDS {}", closed_kinds());
            true
        }
        "tabs-of?" => {
            let entries = tab_entries(state);
            let parts: Vec<String> = entries
                .iter()
                .map(|e| format!("{} [{}]", e.title, e.detail))
                .collect();
            println!("TABENTRIES {}", parts.join(" | "));
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{detail_text, entry_title, parse_go, rank, rank_pane, seen, short_home};

    #[test]
    fn short_home_works() {
        assert_eq!(short_home("/home/u", "/home/u"), "~");
        assert_eq!(short_home("/home/u/x", "/home/u"), "~/x");
        assert_eq!(short_home("/tmp", "/home/u"), "/tmp");
        assert_eq!(short_home("/home/u2", "/home/u"), "/home/u2");
    }

    #[test]
    fn detail_text_joins() {
        assert_eq!(detail_text(2, "~/x", "htop"), "tab 2  \u{00b7}  ~/x  \u{00b7}  htop");
        assert_eq!(detail_text(1, "", ""), "tab 1");
    }

    #[test]
    fn entry_title_works() {
        assert_eq!(entry_title(None, "bash", 1), "bash");
        assert_eq!(entry_title(Some("work"), "bash", 1), "work");
        assert_eq!(entry_title(Some("work"), "bash", 2), "work \u{00b7} bash");
    }

    #[test]
    fn parse_go_works() {
        assert_eq!(parse_go("7"), Some((7, None)));
        assert_eq!(parse_go("7:2"), Some((7, Some(2))));
        assert_eq!(parse_go("x"), None);
        assert_eq!(parse_go("7:2:1"), None);
    }

    #[test]
    fn seen_moves_to_front() {
        let mut v = vec![1, 2, 3];
        seen(&mut v, 3);
        assert_eq!(v, vec![3, 1, 2]);
        seen(&mut v, 3);
        assert_eq!(v, vec![3, 1, 2]);
    }

    #[test]
    fn rank_orders() {
        let s = vec![5, 4, 3];
        assert_eq!(rank(&s, 5, 5), 1);
        assert_eq!(rank(&s, 5, 4), 999);
        assert_eq!(rank(&s, 5, 3), 998);
        assert_eq!(rank(&s, 5, 9), 2);
    }

    #[test]
    fn rank_pane_orders() {
        assert_eq!(rank_pane(1, true), 3);
        assert_eq!(rank_pane(1, false), 2);
        assert_eq!(rank_pane(999, true), 1999);
        assert_eq!(rank_pane(999, false), 1998);
        assert_eq!(rank_pane(2, true), 5);
        assert_eq!(rank_pane(2, false), 4);
    }
}
