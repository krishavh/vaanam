use super::*;
use vte4::prelude::*;

use crate::sessionlog;
use crate::textout::{End, Writer};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;

thread_local! {
    static LOGS: RefCell<Vec<Rc<TabLog>>> = RefCell::new(Vec::new());
    static ENDED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

struct TabLog {
    tab: usize,
    state: Weak<RefCell<State>>,
    writer: RefCell<Writer>,
    path: RefCell<PathBuf>,
    date: RefCell<String>,
    wait: RefCell<VecDeque<String>>,
    panes: RefCell<Vec<PaneLog>>,
    last: Cell<usize>,
    timer: Cell<bool>,
    whole: bool,
}

#[derive(Clone)]
struct PaneLog {
    id: usize,
    next: i64,
    cols: i64,
    tail: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Rest {
    No,
    Pane(usize),
    All,
}

fn filed(raw: &str) -> String {
    let mut out = Vec::new();
    for line in raw.split('\n') {
        if sessionlog::private_remote(line) {
            out.push(sessionlog::PRIVATE_LINE.to_string());
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

fn new_tail(old: &[String], block: &str) -> Vec<String> {
    let mut v: Vec<String> = old
        .iter()
        .map(|s| s.trim_end().to_string())
        .chain(block.split('\n').map(|s| s.trim_end().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    if v.len() > 3 {
        v = v[v.len() - 3..].to_vec();
    }
    v
}

fn after_restored(rows: &[String]) -> Option<usize> {
    rows.iter()
        .rposition(|r| r.starts_with("\u{2500}\u{2500} restored"))
        .map(|i| i + 1)
}

fn find_log(tab: usize) -> Option<Rc<TabLog>> {
    LOGS.with(|l| l.borrow().iter().find(|x| x.tab == tab).cloned())
}

fn tab_terms(state: &Rc<RefCell<State>>, tab: usize) -> Vec<Rc<Term>> {
    let panes = {
        let st = state.borrow();
        st.tabs
            .iter()
            .find(|t| t.id == tab)
            .map(|t| t.panes.clone())
    };
    match panes {
        Some(p) => p.terms(),
        None => Vec::new(),
    }
}

fn waiting_prompt(term: &Rc<Term>, cursor: i64) -> Option<i64> {
    let lg = term.log();
    if lg.active() && lg.at_prompt() {
        lg.prev_prompt(cursor + 1)
    } else {
        None
    }
}

fn rows_text(w: &vte4::Terminal, a: i64, b: i64) -> String {
    w.text_range_format(vte4::Format::Text, a, 0, b, 0)
        .0
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn new_pane(term: &Rc<Term>, whole: bool) -> PaneLog {
    let w = term.widget();
    let first = crate::term::first_row(w);
    let end = crate::term::rows_total(w).1 as i64;
    let page = crate::term::page_rows(w).ceil() as i64;
    let cursor = w.cursor_position().1;
    let cols = w.column_count();
    let mut next = first;
    if whole && end - first <= 2 * page {
        let mut rows = Vec::new();
        let last = cursor.min(end - 1);
        let mut r = first;
        while r <= last && rows.len() < 3000 {
            rows.push(rows_text(w, r, r + 1));
            r += 1;
        }
        if let Some(idx) = after_restored(&rows) {
            next = first + idx as i64;
        }
    } else {
        next = waiting_prompt(term, cursor).unwrap_or(cursor);
    }
    term.spare(1, true);
    PaneLog {
        id: Rc::as_ptr(term) as usize,
        next,
        cols,
        tail: Vec::new(),
    }
}

fn put(log: &Rc<TabLog>, text: String) {
    if !text.is_empty() {
        log.wait.borrow_mut().push_back(text);
    }
}

fn send_wait(log: &Rc<TabLog>, patient: bool) -> bool {
    let mut tries = 0usize;
    loop {
        let text = {
            let mut q = log.wait.borrow_mut();
            match q.pop_front() {
                Some(t) => t,
                None => return true,
            }
        };
        match log.writer.borrow().send(text) {
            Ok(()) => {
                tries = 0;
            }
            Err(text) => {
                log.wait.borrow_mut().push_front(text);
                if patient && tries < 40 {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(5));
                } else {
                    return false;
                }
            }
        }
    }
}

fn end_log(log: &Rc<TabLog>) {
    let terms = match log.state.upgrade() {
        Some(st) => {
            let strip = st.borrow().strip_view.clone();
            strip.set_log(log.tab, false);
            tab_terms(&st, log.tab)
        }
        None => Vec::new(),
    };
    for t in terms {
        t.spare(1, false);
    }
    LOGS.with(|l| {
        l.borrow_mut().retain(|x| x.tab != log.tab);
    });
}

fn say(log_state: &Weak<RefCell<State>>, msg: &str) {
    if let Some(st) = log_state.upgrade() {
        toast(&st, msg, 4000);
    }
}

fn flush(log: &Rc<TabLog>, rest: Rest) {
    if find_log(log.tab).is_none() {
        return;
    }
    let report = log.writer.borrow_mut().report();
    if let Some(rep) = report {
        end_log(log);
        ENDED.with(|e| {
            e.borrow_mut().insert(log.tab);
        });
        let msg = match rep.end {
            End::Full => {
                let mb = log
                    .state
                    .upgrade()
                    .map(|s| s.borrow().cfg.session_log_mb)
                    .unwrap_or(0);
                format!("SESSION LOG STOPPED  \u{00b7}  THE FILE HAS {} MB", mb)
            }
            End::Failed => format!("SESSION LOG STOPPED  \u{00b7}  {}", rep.error),
            End::Done => "SESSION LOG STOPPED".to_string(),
        };
        say(&log.state, &msg);
        return;
    }
    if !send_wait(log, rest != Rest::No) {
        soon(log, 30);
        return;
    }

    let today = now("%Y-%m-%d");
    let need_new = {
        let d = log.date.borrow();
        *d != today
    };
    if need_new {
        log.writer.borrow_mut().finish();
        let dir = sessionlog::dir();
        let time = now("%H%M%S");
        let mut file_opt = None;
        let mut err = String::new();
        for n in 0..50u32 {
            let name = sessionlog::name(&today, &time, log.tab, n);
            let path = dir.join(&name);
            match crate::textout::private_file(&path) {
                Ok(f) => {
                    file_opt = Some((f, path));
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    err = e.to_string();
                    break;
                }
            }
        }
        let (file, path) = match file_opt {
            Some(v) => v,
            None => {
                end_log(log);
                let msg = format!("SESSION LOG STOPPED  \u{00b7}  {}", err);
                say(&log.state, &msg);
                return;
            }
        };
        let mb = {
            let st = log.state.upgrade();
            st.and_then(|s| {
                let b = s.borrow();
                Some(b.cfg.session_log_mb as u64)
            })
            .unwrap_or(0)
        };
        let limit = mb.saturating_mul(1024 * 1024);
        match Writer::start(file, true, limit) {
            Ok(w) => {
                *log.writer.borrow_mut() = w;
                *log.path.borrow_mut() = path;
                *log.date.borrow_mut() = today.clone();
                let header = format!(
                    "Vaanam session log, {} {}\n",
                    today,
                    now("%H:%M")
                );
                put(log, header);
            }
            Err(e) => {
                end_log(log);
                let msg = format!("SESSION LOG STOPPED  \u{00b7}  {}", e);
                say(&log.state, &msg);
                return;
            }
        }
    }

    let terms = match log.state.upgrade() {
        Some(st) => tab_terms(&st, log.tab),
        None => Vec::new(),
    };
    let ids: Vec<usize> = terms.iter().map(|t| Rc::as_ptr(t) as usize).collect();
    {
        let mut ps = log.panes.borrow_mut();
        for t in &terms {
            let id = Rc::as_ptr(t) as usize;
            if !ps.iter().any(|p| p.id == id) {
                ps.push(new_pane(t, log.whole));
            }
        }
        ps.retain(|p| ids.contains(&p.id));
    }

    let mut more = false;
    for (i, term) in terms.iter().enumerate() {
        let id = Rc::as_ptr(term) as usize;
        if crate::outglue::full_screen(term) {
            continue;
        }
        let mut pl = match log.panes.borrow().iter().find(|p| p.id == id).cloned() {
            Some(p) => p,
            None => continue,
        };
        let w = term.widget();
        let first = crate::term::first_row(w);
        let end = crate::term::rows_total(w).1 as i64;
        let page = crate::term::page_rows(w).ceil() as i64;
        let cursor = w.cursor_position().1;
        let cols = w.column_count();
        let prompt = waiting_prompt(term, cursor);

        if pl.cols != cols {
            let lo = first.max(cursor - 4000);
            let mut rows = Vec::new();
            let mut r = lo;
            while r <= cursor {
                let mut s = rows_text(w, r, r + 1);
                if s.ends_with('\n') {
                    s.pop();
                }
                rows.push((r, s));
                r += 1;
            }
            pl.next = sessionlog::place_again(&rows, &pl.tail)
                .unwrap_or_else(|| prompt.unwrap_or(cursor));
            pl.cols = cols;
        }
        if pl.next > cursor + 1 {
            pl.next = first;
        }
        if let Some(n) = sessionlog::lost(pl.next, first, page) {
            put(log, format!("{}\n", sessionlog::lost_line(n)));
        }
        pl.next = pl.next.max(first);

        let all = rest == Rest::All || rest == Rest::Pane(id);
        let ready = sessionlog::ready_end(first, end - first, page, prompt);
        let goal = if all {
            prompt.unwrap_or(cursor + 1).max(ready)
        } else {
            ready
        };
        let mut stop = goal.min(pl.next + if all { 200_000 } else { 4_000 });
        if !all {
            let before = stop;
            while stop > pl.next && stop < goal.max(cursor) && !rows_text(w, stop - 1, stop).ends_with('\n') {
                stop -= 1;
            }
            if stop == pl.next {
                stop = before;
            }
        }
        if stop <= pl.next {
            let mut ps = log.panes.borrow_mut();
            if let Some(p) = ps.iter_mut().find(|p| p.id == id) {
                *p = pl;
            }
            continue;
        }
        let mut text = String::new();
        for part in crate::outglue::private_parts(term, pl.next, stop) {
            match part {
                sessionlog::Part::Private => {
                    text.push_str(sessionlog::PRIVATE_LINE);
                    text.push('\n');
                }
                sessionlog::Part::Rows(a, b) => {
                    text.push_str(&filed(&rows_text(w, a, b)));
                }
            }
        }
        if all && !text.ends_with('\n') {
            text.push('\n');
        }
        if terms.len() > 1 && log.last.get() != id {
            let mut prefix = format!("--- pane {} ---\n", i + 1);
            prefix.push_str(&text);
            text = prefix;
        }
        log.last.set(id);
        pl.tail = new_tail(&pl.tail, &text);
        pl.next = stop;
        put(log, text);
        {
            let mut ps = log.panes.borrow_mut();
            if let Some(p) = ps.iter_mut().find(|p| p.id == id) {
                *p = pl;
            }
        }
        if stop < goal {
            more = true;
        }
    }
    if !send_wait(log, rest != Rest::No) {
        more = true;
    }
    if more && rest == Rest::No {
        soon(log, 30);
    }
}

fn soon(log: &Rc<TabLog>, ms: u64) {
    if log.timer.get() {
        return;
    }
    log.timer.set(true);
    let l = log.clone();
    crate::timers::timeout_add_local_once(Duration::from_millis(ms), move || {
        crate::crash::guard("session-log", || {
            l.timer.set(false);
            flush(&l, Rest::No);
        });
    });
}

fn now(format: &str) -> String {
    gtk4::glib::DateTime::now_local()
        .ok()
        .and_then(|d| d.format(format).ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn begin(state: &Rc<RefCell<State>>, tab: usize, whole: bool) {
    let dir = sessionlog::dir();
    if let Err(e) = crate::textout::private_dir(&dir) {
        let msg = format!("NO SESSION LOG  \u{00b7}  {}", e);
        toast(state, &msg, 4000);
        return;
    }
    let today = now("%Y-%m-%d");
    let (y, m, d) = parse_date(&today).unwrap_or((1970, 1, 1));
    let keep = {
        let st = state.borrow();
        st.cfg.session_log_days
    };
    let _ = sessionlog::clear_old(&dir, (y, m, d), keep);
    let time = now("%H%M%S");
    let mut file_opt = None;
    let mut err = String::new();
    for n in 0..50u32 {
        let name = sessionlog::name(&today, &time, tab, n);
        let path = dir.join(&name);
        match crate::textout::private_file(&path) {
            Ok(f) => {
                file_opt = Some((f, path));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                err = e.to_string();
                break;
            }
        }
    }
    let (file, path) = match file_opt {
        Some(v) => v,
        None => {
            let msg = format!("NO SESSION LOG  \u{00b7}  {}", err);
            toast(state, &msg, 4000);
            return;
        }
    };
    let mb = {
        let st = state.borrow();
        st.cfg.session_log_mb as u64
    };
    let limit = mb.saturating_mul(1024 * 1024);
    let writer = match Writer::start(file, true, limit) {
        Ok(w) => w,
        Err(e) => {
            let msg = format!("NO SESSION LOG  \u{00b7}  {}", e);
            toast(state, &msg, 4000);
            return;
        }
    };
    let log = Rc::new(TabLog {
        tab,
        state: Rc::downgrade(state),
        writer: RefCell::new(writer),
        path: RefCell::new(path),
        date: RefCell::new(today.clone()),
        wait: RefCell::new(VecDeque::new()),
        panes: RefCell::new(Vec::new()),
        last: Cell::new(0),
        timer: Cell::new(false),
        whole,
    });
    let header = format!(
        "Vaanam session log, {} {}, tab {}\n",
        today,
        now("%H:%M"),
        tab
    );
    put(&log, header);
    let terms = tab_terms(state, tab);
    {
        let mut ps = log.panes.borrow_mut();
        for t in &terms {
            ps.push(new_pane(t, whole));
        }
    }
    LOGS.with(|l| l.borrow_mut().push(log.clone()));
    let strip = state.borrow().strip_view.clone();
    strip.set_log(tab, true);
    ENDED.with(|e| {
        e.borrow_mut().remove(&tab);
    });
    if !whole {
        let home = std::env::var("HOME").unwrap_or_default();
        let dir_text = dir.to_string_lossy().to_string();
        let folder = if !home.is_empty() && dir_text.starts_with(&home) {
            format!("~{}", &dir_text[home.len()..])
        } else {
            dir_text
        };
        let msg = format!("SESSION LOG ON  \u{00b7}  {}", folder);
        toast(state, &msg, 4000);
    }
    soon(&log, 100);
}

fn parse_date(s: &str) -> Option<(i32, u32, u32)> {
    let mut it = s.split('-');
    let y = it.next()?.parse::<i32>().ok()?;
    let m = it.next()?.parse::<u32>().ok()?;
    let d = it.next()?.parse::<u32>().ok()?;
    Some((y, m, d))
}

fn stop(state: &Rc<RefCell<State>>, tab: usize, by_user: bool) {
    let log = match find_log(tab) {
        Some(l) => l,
        None => return,
    };
    flush(&log, Rest::All);
    if find_log(tab).is_some() {
        log.writer.borrow_mut().finish();
        let mut waited = 0u64;
        while waited < 300 {
            if log.writer.borrow_mut().report().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            waited += 5;
        }
        let lines = log.writer.borrow_mut().report().map(|r| r.lines).unwrap_or(0);
        end_log(&log);
        if by_user {
            ENDED.with(|e| {
                e.borrow_mut().insert(tab);
            });
            let msg = if lines == 1 {
                "SESSION LOG OFF  \u{00b7}  1 LINE".to_string()
            } else {
                format!("SESSION LOG OFF  \u{00b7}  {} LINES", lines)
            };
            toast(state, &msg, 4000);
        }
    }
}

fn touch(term: &Rc<Term>) {
    let empty = LOGS.with(|l| l.borrow().is_empty());
    if empty {
        return;
    }
    let tab = match crate::panes::home_of(term).map(|p| p.tab_id()) {
        Some(t) => t,
        None => return,
    };
    if let Some(log) = find_log(tab) {
        soon(&log, 200);
    }
}

pub(crate) fn wire(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let w = term.widget().clone();
    let t = Rc::downgrade(term);
    w.connect_contents_changed(move |_| {
        crate::crash::guard("session-log", || {
            if let Some(term) = t.upgrade() {
                touch(&term);
            }
        });
    });
    let t = Rc::downgrade(term);
    term.connect_shell(move |ev| {
        if let ShellEv::Prompt = ev {
            crate::crash::guard("session-log", || {
                if let Some(term) = t.upgrade() {
                    touch(&term);
                }
            });
        }
    });
    let t = Rc::downgrade(term);
    term.connect_exited(move || {
        crate::crash::guard("session-log", || {
            if let Some(term) = t.upgrade() {
                let id = Rc::as_ptr(&term) as usize;
                if let Some(tab) = crate::panes::home_of(&term).map(|p| p.tab_id()) {
                    if let Some(log) = find_log(tab) {
                        flush(&log, Rest::Pane(id));
                    }
                }
            }
        });
    });
    let st = Rc::downgrade(state);
    let t = Rc::downgrade(term);
    crate::timers::idle_add_local_once(move || {
        crate::crash::guard("session-log", || {
            let term = match t.upgrade() {
                Some(x) => x,
                None => return,
            };
            let tab = match crate::panes::home_of(&term).map(|p| p.tab_id()) {
                Some(x) => x,
                None => return,
            };
            let st = match st.upgrade() {
                Some(x) => x,
                None => return,
            };
            let (enabled, ended, has_log) = {
                let s = st.borrow();
                let enabled = s.cfg.session_log;
                let ended = ENDED.with(|e| e.borrow().contains(&tab));
                let has_log = LOGS.with(|l| l.borrow().iter().any(|x| x.tab == tab));
                (enabled, ended, has_log)
            };
            if enabled && !ended && !has_log {
                begin(&st, tab, true);
            }
        });
    });
}

pub(crate) fn closing(state: &Rc<RefCell<State>>, tab: usize) {
    if find_log(tab).is_some() {
        stop(state, tab, false);
    }
}

pub(crate) fn bye() {
    let logs = LOGS.try_with(|l| l.borrow().clone()).unwrap_or_default();
    for log in &logs {
        flush(log, Rest::All);
        log.writer.borrow_mut().finish();
    }
    let mut waited = 0u64;
    while waited < 500 {
        let mut all_done = true;
        for log in &logs {
            if log.writer.borrow_mut().report().is_none() {
                all_done = false;
                break;
            }
        }
        if all_done {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        waited += 5;
    }
    let _ = LOGS.try_with(|l| l.borrow_mut().clear());
}

pub(crate) fn is_mine(id: &str) -> bool {
    id == "session-log"
}

pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if !is_mine(id) {
        return false;
    }
    let tab = state.borrow().active_id;
    if find_log(tab).is_some() {
        stop(state, tab, true);
    } else {
        begin(state, tab, false);
    }
    true
}

pub(crate) fn line(state: &Rc<RefCell<State>>) -> String {
    let tab = state.borrow().active_id;
    match find_log(tab) {
        Some(log) => {
            let file = log
                .path
                .borrow()
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let next = log
                .panes
                .borrow()
                .first()
                .map(|p| p.next)
                .unwrap_or(0);
            format!("LOG tab={} on=true file={} next={}", tab, file, next)
        }
        None => format!("LOG tab={} on=false", tab),
    }
}

pub(crate) fn step(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if step == "log?" {
        println!("{}", line(state));
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filed_private_remote() {
        let s = filed("me@box:~$  secret\nplain\n");
        assert_eq!(s, format!("{}\nplain\n", sessionlog::PRIVATE_LINE));
    }

    #[test]
    fn new_tail_keeps_last_three() {
        let old = vec!["a".to_string(), "b".to_string()];
        let t = new_tail(&old, "c\nd\n\ne\n");
        assert_eq!(t, vec!["c".to_string(), "d".to_string(), "e".to_string()]);
    }

    #[test]
    fn after_restored_finds_last() {
        let rows = vec![
            "x".to_string(),
            "\u{2500}\u{2500} restored 1".to_string(),
            "y".to_string(),
            "\u{2500}\u{2500} restored 2".to_string(),
            "z".to_string(),
        ];
        assert_eq!(after_restored(&rows), Some(4));
    }
}
