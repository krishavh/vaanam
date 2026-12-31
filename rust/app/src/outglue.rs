use super::*;
use vte4::prelude::*;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk4::glib;

use crate::crash::guard;
use crate::pagerfile;
use crate::rowread::piece_after;
use crate::sessionlog::{self, Cmd, Part};
use crate::textout::{self, End, Report, Writer};
use crate::timers;

thread_local! {
    static PAGER_N: RefCell<u32> = const { RefCell::new(0) };
}

pub(crate) fn is_mine(id: &str) -> bool {
    matches!(
        id,
        "scrollback-pager" | "output-pager" | "scrollback-save" | "scrollback-save-plain"
    )
}

pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if !is_mine(id) {
        return false;
    }
    let term = match active_term(state) {
        Some(t) => t,
        None => return true,
    };
    if full_screen(&term) {
        toast(state, "A FULL-SCREEN PROGRAM IS OPEN  ·  CLOSE IT FIRST", 2500);
        return true;
    }
    textglue::copy_leave(state);
    match id {
        "scrollback-pager" => pager(state, false),
        "output-pager" => pager(state, true),
        "scrollback-save" => save(state, true),
        "scrollback-save-plain" => save(state, false),
        _ => {}
    }
    true
}

pub(crate) fn all_rows(term: &Rc<Term>) -> (i64, i64) {
    let w = term.widget();
    let from = crate::term::first_row(w);
    let (_, crow) = w.cursor_position();
    let mut to = crow + 1;
    let total = crate::term::rows_total(w).1 as i64;
    let mut r = crow + 1;
    while r < total {
        let text = w
            .text_range_format(vte4::Format::Text, r, 0, r + 1, 0)
            .0
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !text.trim().is_empty() {
            to = r + 1;
        }
        r += 1;
    }
    (from, to)
}

fn last_output_rows(term: &Rc<Term>) -> Option<(i64, i64)> {
    let (a, b) = term.last_rows()?;
    if b < a {
        None
    } else {
        Some((a, b + 1))
    }
}

fn row_text(w: &vte4::Terminal, row: i64) -> String {
    w.text_range_format(vte4::Format::Text, row, 0, row + 1, 0)
        .0
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// A full-screen program (vim, htop) shows its own screen; VTE then gives only that screen, not the scrollback.
/// With the relay the wire knows it. Without it: the second screen has no scrollback, and the line of the running command is not at its place.
/// The rows of the second screen do not start at 0: they can start below the row of the prompt. So a prompt row above the first row
/// with not more than one page of rows means the second screen is open (or the text was cleared; then it is right to wait too).
pub(crate) fn full_screen(term: &Rc<Term>) -> bool {
    if term.wire().second_screen() {
        return true;
    }
    if term.log().at_prompt() {
        return false;
    }
    let running = {
        let log = term.log();
        log.running()
            .and_then(|r| match r.prompt_row {
                Some(p) if !r.line.is_empty() => Some((p, r.line.clone())),
                _ => None,
            })
    };
    let (p, line) = match running {
        Some(v) => v,
        None => return false,
    };
    let w = term.widget();
    let (first, end) = crate::term::rows_total(w);
    let page = crate::term::page_rows(w);
    if end - first > page + 0.5 {
        return false;
    }
    if (p as f64) < first {
        return true;
    }
    let mut rows = String::new();
    let mut r = p;
    while r < p + 4 {
        rows.push_str(&row_text(w, r));
        r += 1;
    }
    !shows_line(&rows, &line)
}

/// Does the joined text of the rows still show the command line?
pub(crate) fn shows_line(rows: &str, line: &str) -> bool {
    let first = line.lines().next().unwrap_or("");
    let trimmed: String = first.trim().chars().take(12).collect();
    let needle: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if needle.is_empty() {
        return true;
    }
    let hay: String = rows.chars().filter(|c| !c.is_whitespace()).collect();
    hay.contains(&needle)
}

fn has_text(w: &vte4::Terminal, from: i64, to: i64) -> bool {
    if to <= from {
        return false;
    }
    let mut a = from;
    while a < to {
        let b = piece_after(a, to, 500).map(|(_, b)| b).unwrap_or(to);
        let text = w
            .text_range_format(vte4::Format::Text, a, 0, b, 0)
            .0
            .map(|s| s.to_string())
            .unwrap_or_default();
        if !text.trim().is_empty() {
            return true;
        }
        if b <= a {
            break;
        }
        a = b;
    }
    false
}

pub(crate) fn private_parts(term: &Rc<Term>, from: i64, to: i64) -> Vec<Part> {
    let mut prompts: Vec<(i64, Option<i64>, String)> = Vec::new();
    {
        let log = term.log();
        let mut seen: Vec<i64> = Vec::new();
        if let Some(p) = log.prev_prompt(from) {
            seen.push(p);
        }
        let mut p = log.next_prompt(from - 1);
        while let Some(row) = p {
            if row >= to {
                break;
            }
            if !seen.contains(&row) {
                seen.push(row);
            }
            p = log.next_prompt(row);
        }
        for row in seen {
            let next = log.next_prompt(row);
            let line = log
                .recs()
                .iter()
                .find(|r| r.prompt_row == Some(row))
                .map(|r| r.line.clone())
                .unwrap_or_default();
            prompts.push((row, next, line));
        }
    }
    let w = term.widget();
    let mut cmds = Vec::new();
    for (row, next, line) in prompts {
        let mut rows = Vec::new();
        if line.is_empty() {
            let end = next.unwrap_or(to).min(row + 4);
            let mut r = row;
            while r < end {
                rows.push(row_text(w, r));
                r += 1;
            }
        }
        cmds.push(Cmd {
            from: row,
            to: next,
            line,
            rows,
        });
    }
    let ranges = sessionlog::private_ranges(&cmds);
    sessionlog::parts(from, to, &ranges)
}

struct Job {
    state: Weak<RefCell<State>>,
    term: Weak<Term>,
    parts: VecDeque<Part>,
    cols: i64,
    writer: Writer,
    wait: Option<String>,
    closed: bool,
    done: Option<Box<dyn FnOnce(&Rc<RefCell<State>>, Report)>>,
    ticket: Option<crate::bulkglue::Ticket>,
    read: i64,
    total: i64,
}

fn copy_out(
    state: &Rc<RefCell<State>>,
    term: &Rc<Term>,
    what: &str,
    parts: Vec<Part>,
    writer: Writer,
    done: Box<dyn FnOnce(&Rc<RefCell<State>>, Report)>,
) {
    let total: i64 = parts
        .iter()
        .map(|p| match p {
            Part::Rows(a, b) => (b - a).max(0),
            Part::Private => 0,
        })
        .sum();
    let ticket = if total > 50_000 {
        Some(crate::bulkglue::begin(state, term, what, false))
    } else {
        None
    };
    let job = Rc::new(RefCell::new(Job {
        state: Rc::downgrade(state),
        term: Rc::downgrade(term),
        parts: VecDeque::from(parts),
        cols: term.widget().column_count(),
        writer,
        wait: None,
        closed: false,
        done: Some(done),
        ticket,
        read: 0,
        total,
    }));
    if step_job(&job) {
        timers::slices(move || {
            guard("copy-out", || {
                if step_job(&job) {
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            })
            .unwrap_or(glib::ControlFlow::Break)
        });
    }
}

fn step_job(job: &Rc<RefCell<Job>>) -> bool {
    let stopped = {
        let j = job.borrow();
        match j.ticket.as_ref() {
            Some(t) => t.stopped(),
            None => false,
        }
    };
    if stopped {
        {
            let mut j = job.borrow_mut();
            j.writer.finish();
            j.closed = true;
        }
        return finish_failed(job, "stopped".to_string());
    }
    let rep = {
        let mut j = job.borrow_mut();
        j.writer.report()
    };
    if let Some(rep) = rep {
        let (done, state) = {
            let mut j = job.borrow_mut();
            j.ticket.take();
            (j.done.take(), j.state.upgrade())
        };
        if let (Some(done), Some(state)) = (done, state) {
            done(&state, rep);
        }
        return false;
    }

    let wait = {
        let mut j = job.borrow_mut();
        j.wait.take()
    };
    if let Some(text) = wait {
        let res = {
            let j = job.borrow();
            j.writer.send(text)
        };
        if let Err(text) = res {
            let mut j = job.borrow_mut();
            j.wait = Some(text);
            return true;
        }
    }

    let (term, cols, closed) = {
        let j = job.borrow();
        (j.term.upgrade(), j.cols, j.closed)
    };

    if let Some(t) = &term {
        let now_cols = t.widget().column_count();
        if now_cols != cols {
            let mut j = job.borrow_mut();
            j.writer.finish();
            j.closed = true;
            drop(j);
            return finish_failed(job, "the width of the window changed, try again".to_string());
        }
    } else if !closed {
        let mut j = job.borrow_mut();
        j.parts.clear();
        j.wait = None;
        j.writer.finish();
        j.closed = true;
    }

    if !closed {
        let next = {
            let mut j = job.borrow_mut();
            j.parts.pop_front()
        };
        if let Some(part) = next {
            match part {
                Part::Private => {
                    let text = format!("{}\n", sessionlog::PRIVATE_LINE);
                    let res = {
                        let j = job.borrow();
                        j.writer.send(text)
                    };
                    if let Err(text) = res {
                        let mut j = job.borrow_mut();
                        j.wait = Some(text);
                    }
                    return true;
                }
                Part::Rows(a, b) => {
                    if let Some((a2, b2)) = piece_after(a, b, 2000) {
                        if b2 < b {
                            let mut j = job.borrow_mut();
                            j.parts.push_front(Part::Rows(b2, b));
                        }
                        if let Some(t) = term {
                            let text = t
                                .widget()
                                .text_range_format(vte4::Format::Text, a2, 0, b2, 0)
                                .0
                                .map(|s| s.to_string())
                                .unwrap_or_default();
                            let res = {
                                let j = job.borrow();
                                j.writer.send(text)
                            };
                            if let Err(text) = res {
                                let mut j = job.borrow_mut();
                                j.wait = Some(text);
                            }
                        }
                        {
                            let mut j = job.borrow_mut();
                            j.read += (b2 - a2).max(0);
                        }
                        let (state, read, total) = {
                            let j = job.borrow();
                            (j.state.upgrade(), j.read, j.total)
                        };
                        if let Some(state) = state {
                            let j = job.borrow();
                            if let Some(t) = j.ticket.as_ref() {
                                t.show(&state, read, total);
                            }
                        }
                    }
                    return true;
                }
            }
        }
    }

    let mut j = job.borrow_mut();
    if !j.closed {
        j.writer.finish();
        j.closed = true;
    }
    let rep = j.writer.report();
    if let Some(rep) = rep {
        j.ticket.take();
        let done = j.done.take();
        let state = j.state.upgrade();
        drop(j);
        if let (Some(done), Some(state)) = (done, state) {
            done(&state, rep);
        }
        return false;
    }
    true
}

fn finish_failed(job: &Rc<RefCell<Job>>, err: String) -> bool {
    let mut j = job.borrow_mut();
    j.ticket.take();
    let rep = Report {
        end: End::Failed,
        lines: 0,
        changed: 0,
        bytes: 0,
        error: err,
    };
    let done = j.done.take();
    let state = j.state.upgrade();
    drop(j);
    if let (Some(done), Some(state)) = (done, state) {
        done(&state, rep);
    }
    false
}

/// The note for a failed save or pager run. "stopped" is the Esc key.
pub(crate) fn failed_text(save: bool, error: &str) -> String {
    if error == "stopped" {
        if save {
            "NOT SAVED  \u{00b7}  STOPPED  \u{00b7}  THE FILE IS NOT COMPLETE".to_string()
        } else {
            "STOPPED".to_string()
        }
    } else if save {
        format!("NOT SAVED  \u{00b7}  {}", error)
    } else {
        format!("NOT ENOUGH ROOM FOR THE SCROLLBACK  \u{00b7}  {}", error)
    }
}

/// VTE tells the new pty its size a few ms after the program started, so the program
/// gets SIGWINCH while it starts; `less` then throws away the first key after it.
/// Wait a moment before the exec so the size is set before the program runs.
fn after_size(command: &[String]) -> Vec<String> {
    let mut v = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        "sleep 0.1; exec \"$@\"".to_string(),
        "sh".to_string(),
    ];
    v.extend(command.iter().cloned());
    v
}

fn pager(state: &Rc<RefCell<State>>, only_last: bool) {
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let rows = if only_last {
        last_output_rows(&term)
    } else {
        Some(all_rows(&term))
    };
    let (from, to) = match rows {
        Some((a, b)) if b > a && has_text(term.widget(), a, b) => (a, b),
        _ => {
            toast(
                state,
                if only_last {
                    "NOTHING TO SHOW YET"
                } else {
                    "NOTHING TO SHOW YET"
                },
                1800,
            );
            return;
        }
    };
    let dir = pagerfile::dir();
    if let Err(e) = textout::private_dir(&dir) {
        toast(state, &format!("NOT ENOUGH ROOM FOR THE SCROLLBACK  ·  {}", e), 2500);
        return;
    }
    let n = PAGER_N.with(|c| {
        let mut c = c.borrow_mut();
        *c = c.wrapping_add(1);
        *c
    });
    let path = dir.join(pagerfile::name(std::process::id(), n));
    let cfg = state.borrow().cfg.clone();
    let pager_env = std::env::var("PAGER").ok();
    let command = match pagerfile::command(
        &cfg.scrollback_command,
        pager_env.as_deref(),
        !only_last,
        &path,
        &|p| crate::os::has_program(p),
    ) {
        Some(c) => c,
        None => {
            toast(state, "NO PAGER FOUND  ·  SET scrollback_command", 2500);
            return;
        }
    };
    let file = match textout::private_file(&path) {
        Ok(f) => f,
        Err(e) => {
            toast(state, &format!("NOT ENOUGH ROOM FOR THE SCROLLBACK  ·  {}", e), 2500);
            return;
        }
    };
    let writer = match Writer::start(file, false, 0) {
        Ok(w) => w,
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            toast(state, &format!("NOT ENOUGH ROOM FOR THE SCROLLBACK  ·  {}", e), 2500);
            return;
        }
    };
    let source = state.borrow().active_id;
    let source_cwd = term.base_dir();
    let title = if only_last { "Last output" } else { "Scrollback" };
    let path_done = path.clone();
    let done = Box::new(move |st: &Rc<RefCell<State>>, rep: Report| {
        if rep.end != End::Done {
            let _ = std::fs::remove_file(&path_done);
            toast(st, &failed_text(false, &rep.error), 2500);
            return;
        }
        let id = add_tab(
            st,
            source_cwd.as_deref(),
            Some(&exec_line(&after_size(&command))),
        );
        let strip = st.borrow().strip_view.clone();
        strip.set_name(id, Some(title));
        {
            let mut s = st.borrow_mut();
            if let Some(tab) = s.tabs.iter_mut().find(|t| t.id == id) {
                tab.name = Some(title.to_string());
            }
        }
        let new_term = st
            .borrow()
            .tabs
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.panes.active());
        if let Some(nt) = new_term {
            let p2 = path_done.clone();
            nt.widget().connect_destroy(move |_| {
                let _ = std::fs::remove_file(&p2);
            });
            let st2 = Rc::downgrade(st);
            let p3 = path_done.clone();
            nt.connect_exited(move || {
                let _ = std::fs::remove_file(&p3);
                if let Some(st2) = st2.upgrade() {
                    if st2.borrow().tabs.iter().any(|t| t.id == source) {
                        switch_to_tab(&st2, source);
                    }
                }
            });
        }
    });
    copy_out(state, &term, "READING", vec![Part::Rows(from, to)], writer, done);
}

fn save(state: &Rc<RefCell<State>>, filter: bool) {
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let weak = Rc::downgrade(&term);
    let dialog = gtk4::FileDialog::new();
    dialog.set_title(if filter {
        "Save the scrollback"
    } else {
        "Save the scrollback, secrets included"
    });
    let name = glib::DateTime::now_local()
        .ok()
        .and_then(|d| d.format("%Y-%m-%d-%H%M").ok())
        .map(|s| format!("vaanam-{}.txt", s))
        .unwrap_or_else(|| "vaanam-scrollback.txt".to_string());
    dialog.set_initial_name(Some(&name));
    let st = state.clone();
    let win = state.borrow().window.clone();
    dialog.save(Some(&win), None::<&gio::Cancellable>, move |res| {
        let file = match res {
            Ok(f) => f,
            Err(_) => return,
        };
        let path = match file.path() {
            Some(p) => p,
            None => return,
        };
        if let Some(t) = weak.upgrade() {
            save_to(&st, &t, path, filter);
        }
    });
}

pub(crate) fn save_to(state: &Rc<RefCell<State>>, term: &Rc<Term>, path: PathBuf, filter: bool) {
    let (from, to) = all_rows(term);
    if to <= from || !has_text(term.widget(), from, to) {
        toast(state, "NOTHING TO SAVE YET", 1800);
        return;
    }
    let file = match std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) => {
            toast(state, &format!("NOT SAVED  ·  {}", e), 2500);
            return;
        }
    };
    let parts = if filter {
        private_parts(term, from, to)
    } else {
        vec![Part::Rows(from, to)]
    };
    let writer = match Writer::start(file, filter, 0) {
        Ok(w) => w,
        Err(e) => {
            toast(state, &format!("NOT SAVED  ·  {}", e), 2500);
            return;
        }
    };
    let hidden_parts = parts
        .iter()
        .filter(|p| matches!(p, Part::Private))
        .count() as u64;
    let done = Box::new(move |st: &Rc<RefCell<State>>, rep: Report| {
        if rep.end == End::Failed {
            toast(st, &failed_text(true, &rep.error), 2500);
            return;
        }
        let hidden = rep.changed + hidden_parts;
        let msg = saved_text(rep.lines, hidden, filter);
        toast(st, &msg, 2500);
        println!(
            "SAVED lines={} hidden={} end={:?}",
            rep.lines, hidden, rep.end
        );
    });
    copy_out(state, term, "SAVING", parts, writer, done);
}

pub(crate) fn saved_text(lines: u64, hidden: u64, filter: bool) -> String {
    let line_word = if lines == 1 { "LINE" } else { "LINES" };
    if !filter {
        format!("SAVED  ·  {} {}  ·  SECRETS INCLUDED", lines, line_word)
    } else if hidden == 0 {
        format!("SAVED  ·  {} {}  ·  NOTHING HIDDEN", lines, line_word)
    } else {
        format!("SAVED  ·  {} {}  ·  {} HIDDEN", lines, line_word, hidden)
    }
}

pub(crate) fn step(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if let Some(path) = step.strip_prefix("save-text:") {
        if let Some(t) = active_term(state) {
            save_to(state, &t, PathBuf::from(path), true);
        }
        return true;
    }
    if let Some(path) = step.strip_prefix("save-text-plain:") {
        if let Some(t) = active_term(state) {
            save_to(state, &t, PathBuf::from(path), false);
        }
        return true;
    }
    if step == "outfiles?" {
        let dir = pagerfile::dir();
        let mut n = 0usize;
        let mut modes = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if pagerfile::pid_of(&name).is_some() {
                    n += 1;
                    if let Ok(md) = e.metadata() {
                        use std::os::unix::fs::PermissionsExt;
                        modes.push(format!("{:o}", md.permissions().mode() & 0o777));
                    }
                }
            }
        }
        modes.sort();
        modes.dedup();
        println!("OUTFILES n={} modes={}", n, modes.join(","));
        return true;
    }
    false
}

pub(crate) fn start(keep_days: u32) {
    let _ = guard("pagerfile clear", || {
        pagerfile::clear_stale(&pagerfile::dir());
    });
    let _ = guard("old logs", || {
        if let Ok(dt) = glib::DateTime::now_local() {
            let today = (dt.year(), dt.month() as u32, dt.day_of_month() as u32);
            sessionlog::clear_old(&sessionlog::dir(), today, keep_days);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_text_forms() {
        assert_eq!(saved_text(1, 0, true), "SAVED  ·  1 LINE  ·  NOTHING HIDDEN");
        assert_eq!(saved_text(1200, 3, true), "SAVED  ·  1200 LINES  ·  3 HIDDEN");
        assert_eq!(
            saved_text(1200, 0, false),
            "SAVED  ·  1200 LINES  ·  SECRETS INCLUDED"
        );
    }

    #[test]
    fn after_size_waits_for_the_pty_size() {
        let cmd = vec![
            "less".to_string(),
            "+G".to_string(),
            "/x/a b.txt".to_string(),
        ];
        let out = after_size(&cmd);
        assert_eq!(out.len(), 7);
        assert_eq!(out[0], "/bin/sh");
        assert_eq!(out[2], "sleep 0.1; exec \"$@\"");
        assert_eq!(&out[4..], &cmd[..]);
    }

    #[test]
    fn failed_text_forms() {
        assert_eq!(
            failed_text(true, "stopped"),
            "NOT SAVED  \u{00b7}  STOPPED  \u{00b7}  THE FILE IS NOT COMPLETE"
        );
        assert_eq!(failed_text(false, "stopped"), "STOPPED");
        assert_eq!(failed_text(true, "disk full"), "NOT SAVED  \u{00b7}  disk full");
        assert_eq!(
            failed_text(false, "disk full"),
            "NOT ENOUGH ROOM FOR THE SCROLLBACK  \u{00b7}  disk full"
        );
    }

    #[test]
    fn shows_line_cases() {
        assert!(shows_line("$ vim notes.txt", "vim notes.txt"));
        assert!(!shows_line("~  ~", "vim notes.txt"));
        assert!(shows_line("$ vim notes.txt", "vim notes.txt"));
        assert!(shows_line("", ""));
    }
}
