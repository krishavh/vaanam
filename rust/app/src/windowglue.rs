//! Tabs between windows and named workspaces.
//! Part of the window: uses the mail box of handoff.rs, the workspace files and the session glue.

use super::*;

use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Stdio;

#[derive(Debug, Clone, PartialEq)]
enum Ask {
    Save,
    Rename(String),
    Delete(String),
    Replace { name: String, from: Option<String> },
}

thread_local! {
    static SERVER: std::cell::RefCell<Option<handoff::Server>> = std::cell::RefCell::new(None);
    static NAME_ENTRY: std::cell::RefCell<Option<gtk4::Entry>> = std::cell::RefCell::new(None);
    static ASK: std::cell::RefCell<Option<Ask>> = std::cell::RefCell::new(None);
    static ASK_AT: std::cell::Cell<Option<std::time::Instant>> = std::cell::Cell::new(None);
}

fn question_text(a: &Ask) -> String {
    match a {
        Ask::Delete(name) => format!(
            "Delete workspace {}?  Enter = delete, Esc = keep it",
            name
        ),
        Ask::Replace { name, .. } => format!(
            "Workspace {} exists.  Enter = replace it, Esc = keep it",
            name
        ),
        _ => String::new(),
    }
}

fn ask_kind(a: &Option<Ask>) -> &'static str {
    match a {
        Some(Ask::Save) => "save",
        Some(Ask::Rename(_)) => "rename",
        Some(Ask::Delete(_)) => "delete",
        Some(Ask::Replace { .. }) => "replace",
        None => "-",
    }
}

fn ask(state: &Rc<RefCell<State>>, what: Ask) {
    let entry = ensure_entry(state);
    let (editable, placeholder, text, select_all, name, speak) = match &what {
        Ask::Save => (
            true,
            Some("Name of the workspace, then Enter"),
            String::new(),
            false,
            "Name of the workspace".to_string(),
            false,
        ),
        Ask::Rename(old) => (
            true,
            Some("New name of the workspace, then Enter"),
            old.clone(),
            true,
            "New name of the workspace".to_string(),
            false,
        ),
        Ask::Delete(_) | Ask::Replace { .. } => {
            let q = question_text(&what);
            (false, None, q.clone(), false, q, true)
        }
    };
    ASK.with(|c| *c.borrow_mut() = Some(what));
    ASK_AT.with(|c| c.set(Some(std::time::Instant::now())));
    crate::a11y::name(&entry, &name);
    entry.set_editable(editable);
    entry.set_placeholder_text(placeholder);
    entry.set_text(&text);
    if select_all {
        entry.select_region(0, -1);
    }
    entry.set_visible(true);
    entry.grab_focus();
    if speak {
        crate::a11y::say(&entry, &text, true);
    }
}

fn too_soon() -> bool {
    ASK_AT.with(|c| match c.get() {
        Some(t) => t.elapsed() < Duration::from_millis(400),
        None => false,
    })
}

fn close_entry(state: &Rc<RefCell<State>>) {
    ASK.with(|c| *c.borrow_mut() = None);
    ASK_AT.with(|c| c.set(None));
    let entry = NAME_ENTRY.with(|c| c.borrow().clone());
    if let Some(e) = entry {
        e.set_visible(false);
        e.set_editable(true);
    }
    focus_focus_terminal(state);
}

/// Close the name field (called when the keyboard goes to a terminal).
pub(crate) fn leave_name(state: &Rc<RefCell<State>>) {
    close_entry(state);
}

fn handle_save(state: &Rc<RefCell<State>>, text: &str) {
    let Some(clean) = workspace::clean_name(text) else {
        toast(state, "NO NAME, NOT SAVED", 2500);
        close_entry(state);
        return;
    };
    if workspace::exists(&focus_data_dir(), &clean) {
        ask(
            state,
            Ask::Replace {
                name: clean,
                from: None,
            },
        );
        return;
    }
    let _ = save_as(state, &clean);
    close_entry(state);
}

fn handle_rename(state: &Rc<RefCell<State>>, old: &str, text: &str) {
    let Some(clean) = workspace::clean_name(text) else {
        toast(state, "NO NAME, NOT RENAMED", 2500);
        close_entry(state);
        return;
    };
    if clean == old {
        close_entry(state);
        return;
    }
    if workspace::exists(&focus_data_dir(), &clean) {
        ask(
            state,
            Ask::Replace {
                name: clean,
                from: Some(old.to_string()),
            },
        );
        return;
    }
    do_rename(state, old, &clean);
    close_entry(state);
}

fn do_rename(state: &Rc<RefCell<State>>, old: &str, new: &str) {
    match workspace::rename(&focus_data_dir(), old, new) {
        Ok(clean) => {
            crate::wsglue::name_changed(state, old, Some(&clean));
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

fn do_delete(state: &Rc<RefCell<State>>, name: &str) {
    match workspace::delete(&focus_data_dir(), name) {
        Ok(()) => {
            crate::wsglue::name_changed(state, name, None);
            toast(
                state,
                &format!("WORKSPACE {} DELETED", name.to_uppercase()),
                2500,
            );
        }
        Err(e) => {
            eprintln!("vaanam-rs: delete workspace: {}", e);
            toast(state, "COULD NOT DELETE THE WORKSPACE", 2500);
        }
    }
}

/// Start the mail box of this window and answer questions from other windows.
pub(crate) fn start(state: &Rc<RefCell<State>>) {
    let server = match handoff::Server::open() {
        Some(s) => s,
        None => {
            quickglue::start(state);
            return;
        }
    };
    let fd = server.fd();
    SERVER.with(|cell| {
        *cell.borrow_mut() = Some(server);
    });
    // A window that was killed leaves its socket file behind: clear it away.
    let _ = handoff::others();
    let weak = Rc::downgrade(state);
    crate::timers::on_readable(fd, move || {
        let Some(st) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if !serve(&st) {
            // The socket is readable but accept cannot take the connection (no free file
            // descriptor): without a pause the watch would fire again at once and spin.
            std::thread::sleep(Duration::from_millis(20));
        }
        glib::ControlFlow::Continue
    });
    quickglue::start(state);
}

/// False: nobody could be answered.
fn serve(state: &Rc<RefCell<State>>) -> bool {
    let mut got = false;
    loop {
        let next = SERVER.with(|cell| {
            cell.borrow().as_ref().and_then(|srv| srv.poll())
        });
        let Some((question, stream)) = next else {
            break;
        };
        got = true;
        answer(state, question, stream);
    }
    got
}

fn answer(state: &Rc<RefCell<State>>, question: handoff::Question, stream: UnixStream) {
    match question {
        handoff::Question::Tab(id) => give(state, id, stream),
        handoff::Question::State => {
            let text = if quick::is_quick() {
                "{}".to_string()
            } else {
                workspace::win_to_value(&this_window(state)).to_string()
            };
            let _ = handoff::give_state(&stream, &text);
        }
        handoff::Question::Come { from, tab } => {
            let _ = pull(state, from, tab);
            let win = state.borrow().window.clone();
            win.present();
        }
        handoff::Question::Quick { show_only } => {
            if quick::is_quick() {
                quickglue::asked(state, show_only);
                let _ = handoff::heard(&stream);
            }
        }
    }
}

fn give(state: &Rc<RefCell<State>>, id: usize, stream: UnixStream) {
    let panes = {
        let s = state.borrow();
        match find_tab_index(&s, id) {
            Some(i) => s.tabs[i].panes.clone(),
            None => return,
        }
    };
    if panes.is_zoomed() {
        panes.zoom();
    }
    let terms: Vec<Rc<Term>> = {
        let s = state.borrow();
        match find_tab_index(&s, id) {
            Some(i) => s.tabs[i].panes.terms(),
            None => return,
        }
    };
    if terms.is_empty() {
        return;
    }
    let decided = Rc::new(Cell::new(false));
    let answered = Rc::new(Cell::new(0usize));
    let total = terms.len();
    let refused: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(vec![false; total]));
    let asked: Rc<RefCell<Vec<Rc<Term>>>> = Rc::new(RefCell::new(Vec::new()));
    let stream_cell = Rc::new(RefCell::new(Some(stream)));
    let st = state.clone();
    let terms_c = terms.clone();
    let decided_c = decided.clone();
    let answered_c = answered.clone();
    let refused_c = refused.clone();
    let asked_c = asked.clone();
    let stream_c = stream_cell.clone();
    let finish = move |ok: bool| {
        if decided_c.replace(true) {
            return;
        }
        if ok {
            give_now(&st, id, stream_c.borrow_mut().take(), &terms_c);
        } else {
            let asked = asked_c.borrow();
            let refused = refused_c.borrow();
            for (i, t) in asked.iter().enumerate() {
                if !refused.get(i).copied().unwrap_or(false) {
                    t.unsettle();
                }
            }
            toast(&st, "THE TAB STAYS HERE", 2500);
        }
    };
    let finish = Rc::new(finish);
    for (i, term) in terms.iter().enumerate() {
        if decided.get() {
            break;
        }
        asked.borrow_mut().push(term.clone());
        let f = finish.clone();
        let answered_c = answered_c.clone();
        let refused_c = refused.clone();
        let total = total;
        term.settle(Box::new(move |ok| {
            crate::crash::guard("settle", || {
                if !ok {
                    {
                        let mut r = refused_c.borrow_mut();
                        if let Some(slot) = r.get_mut(i) {
                            *slot = true;
                        }
                    }
                    f(false);
                    return;
                }
                let n = answered_c.get() + 1;
                answered_c.set(n);
                if n == total {
                    f(true);
                }
            });
        }));
    }
    let f_timeout = finish.clone();
    crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
        crate::crash::guard("settle timeout", || {
            f_timeout(false);
        });
    });
}

fn give_now(
    state: &Rc<RefCell<State>>,
    id: usize,
    stream: Option<UnixStream>,
    settled: &[Rc<Term>],
) {
    let stream = match stream {
        Some(s) => s,
        None => return,
    };
    let found = {
        let s = state.borrow();
        match find_tab_index(&s, id) {
            Some(i) => {
                let t = &s.tabs[i];
                let ts = sessionglue::tab_state(t, true, s.cfg.restore_lines);
                let terms = t.panes.terms();
                Some((ts, terms))
            }
            None => None,
        }
    };
    let (tab_state, terms) = match found {
        Some(v) => v,
        None => {
            for t in settled {
                t.unsettle();
            }
            toast(state, "THE TAB STAYS HERE", 2500);
            return;
        }
    };
    if terms.len() != settled.len()
        || !terms
            .iter()
            .zip(settled.iter())
            .all(|(a, b)| Rc::ptr_eq(a, b))
    {
        for t in settled {
            t.unsettle();
        }
        toast(state, "THE TAB STAYS HERE", 2500);
        return;
    }
    if terms.is_empty() {
        return;
    }
    let pids: Vec<i32> = terms.iter().map(|t| t.pid()).collect();
    let sess = session::Session {
        version: 2,
        tabs: vec![tab_state],
        active_tab: 0,
        width: None,
        height: None,
        maximized: false,
        theme: None,
        font_scale: None,
        saved_at: session_now_secs(),
        pids: vec![pids],
    };
    let mut lent: Vec<(i32, OwnedFd)> = Vec::with_capacity(terms.len());
    let mut carries: Vec<(i32, crate::carry::Carry)> = Vec::with_capacity(terms.len());
    let mut failed = false;
    for term in &terms {
        match term.lend() {
            Some((pid, fd, carry)) if pid > 0 => {
                lent.push((pid, fd));
                carries.push((pid, carry));
            }
            _ => {
                failed = true;
                break;
            }
        }
    }
    if failed {
        for term in &terms {
            term.give_back();
        }
        return;
    }
    let text = crate::carry::add(&session::to_json(&sess), &carries);
    let shells: Vec<(i32, std::os::fd::BorrowedFd<'_>)> =
        lent.iter().map(|(pid, fd)| (*pid, fd.as_fd())).collect();
    if handoff::give_tab(&stream, &text, &shells) {
        for term in &terms {
            term.let_go();
        }
        drop_tab(state, id);
    } else {
        for term in &terms {
            term.give_back();
        }
        toast(state, "THE TAB STAYS HERE", 2500);
    }
}

/// Pull a tab out of another window.
pub(crate) fn pull(state: &Rc<RefCell<State>>, from: i32, tab: usize) -> bool {
    if from == std::process::id() as i32 {
        return false;
    }
    let Some((text, shells)) = handoff::take_tab(from, tab) else {
        toast(state, "THE TAB COULD NOT COME", 2500);
        return false;
    };
    let Some(sess) = session::from_json(&text) else {
        toast(state, "THE TAB COULD NOT COME", 2500);
        return false;
    };
    let Some(t) = sess.tabs.first() else {
        toast(state, "THE TAB COULD NOT COME", 2500);
        return false;
    };
    crate::carry::put(crate::carry::read(&text));
    let mut held: Vec<Held> = shells;
    let pids: &[i32] = sess.pids.first().map(|v| v.as_slice()).unwrap_or(&[]);
    let id = restore_tab(state, t, sess.saved_at, session_now_secs(), pids, &mut held);
    let Some(id) = id else {
        crate::carry::clear();
        toast(state, "THE TAB COULD NOT COME", 2500);
        return false;
    };
    switch_to_tab(state, id);
    paneglue::apply_look(state);
    focus_focus_terminal(state);
    for h in held.drain(..) {
        add_tab_restored(state, None, None, None, None, Some(h));
    }
    crate::carry::clear();
    true
}

/// The tab was dropped outside of every window.
pub(crate) fn torn(state: &Rc<RefCell<State>>, id: usize) {
    let count = state.borrow().tabs.len();
    if count <= 1 {
        return;
    }
    tear_off(state, id);
}

/// Move the active tab to a window of its own.
pub(crate) fn action_tab_window(state: &Rc<RefCell<State>>) {
    let (count, id) = {
        let s = state.borrow();
        (s.tabs.len(), s.active_id)
    };
    if count <= 1 {
        toast(state, "THIS WINDOW HAS ONLY THIS TAB", 2500);
        return;
    }
    tear_off(state, id);
}

/// Start a copy of this program with `args`. Prints the error and shows a toast on failure.
fn start_self(
    state: &Rc<RefCell<State>>,
    args: &[String],
    script: Option<String>,
    out: Option<PathBuf>,
) -> bool {
    let exe = match os::exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("vaanam-rs: start window: {}", e);
            toast(state, "COULD NOT START A NEW WINDOW", 2500);
            return false;
        }
    };
    let mut cmd = std::process::Command::new(exe);
    for a in args {
        cmd.arg(a);
    }
    cmd.env("VAANAM_RESTORE", "0").stdin(Stdio::null());
    if let Some(s) = script {
        cmd.arg("--script").arg(s);
    }
    if let Some(path) = out {
        match std::fs::File::create(&path) {
            Ok(f) => {
                let f2 = match f.try_clone() {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("vaanam-rs: start window: {}", e);
                        toast(state, "COULD NOT START A NEW WINDOW", 2500);
                        return false;
                    }
                };
                cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2));
            }
            Err(e) => {
                eprintln!("vaanam-rs: start window: {}", e);
                toast(state, "COULD NOT START A NEW WINDOW", 2500);
                return false;
            }
        }
    } else {
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
    }
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(e) => {
            eprintln!("vaanam-rs: start window: {}", e);
            toast(state, "COULD NOT START A NEW WINDOW", 2500);
            false
        }
    }
}

/// Start a new window that pulls tab `id` from this one.
pub(crate) fn tear_off(state: &Rc<RefCell<State>>, id: usize) {
    if std::env::var("VAANAM_NEW_WINDOW_DRY").ok().as_deref() == Some("1") {
        println!("TEAR-OFF take={}", id);
        return;
    }
    let args = vec![
        "--take".to_string(),
        format!("{}:{}", std::process::id(), id),
    ];
    let script = std::env::var("VAANAM_TAKE_SCRIPT").ok();
    let out = std::env::var("VAANAM_TAKE_OUT").ok().map(PathBuf::from);
    let _ = start_self(state, &args, script, out);
}

/// Move the active tab to the next window.
pub(crate) fn action_tab_to_window(state: &Rc<RefCell<State>>) {
    let id = state.borrow().active_id;
    let holder = quick::holder();
    let others: Vec<i32> = handoff::others()
        .into_iter()
        .filter(|p| Some(*p) != holder)
        .collect();
    if others.is_empty() {
        toast(state, "NO OTHER WINDOW", 2500);
        return;
    }
    let own = std::process::id() as i32;
    let to = others
        .iter()
        .copied()
        .find(|p| *p > own)
        .unwrap_or(others[0]);
    if !handoff::ask_come(to, id) {
        toast(state, "THE OTHER WINDOW DOES NOT ANSWER", 2500);
    }
}

/// A tab of another window was dropped here.
pub(crate) fn on_drop(state: &Rc<RefCell<State>>, text: &str) -> bool {
    let Some((tab, pid)) = handoff::parse_drag(text) else {
        return false;
    };
    if pid == 0 || pid == std::process::id() as i32 {
        return false;
    }
    let st = state.clone();
    crate::timers::idle_add_local_once(move || {
        let _ = pull(&st, pid, tab);
    });
    true
}

/// The picture of this window for a workspace.
pub(crate) fn this_window(state: &Rc<RefCell<State>>) -> workspace::Win {
    let lines: Vec<Vec<Option<String>>> = {
        let s = state.borrow();
        s.tabs
            .iter()
            .map(|t| {
                t.panes
                    .terms()
                    .iter()
                    .map(|term| {
                        if running_in(&[term.clone()]).is_empty() {
                            None
                        } else {
                            term.log()
                                .running()
                                .and_then(|r| workspace::keep_line(&r.line))
                        }
                    })
                    .collect()
            })
            .collect()
    };
    let session = workspace::strip(build_session(state));
    workspace::Win { session, lines }
}

/// Save all windows under `name`.
pub(crate) fn save_as(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let Some(clean) = workspace::clean_name(name) else {
        toast(state, "NO NAME, NOT SAVED", 2500);
        return false;
    };
    let mut windows = vec![this_window(state)];
    for pid in handoff::others() {
        if let Some(text) = handoff::ask_state(pid) {
            if let Some(win) = workspace::win_from_value(&serde_json::from_str(&text).unwrap_or(serde_json::Value::Null)) {
                windows.push(win);
            }
        }
    }
    let w = workspace::Workspace {
        name: clean.clone(),
        saved_at: session_now_secs(),
        windows,
    };
    match workspace::save(&focus_data_dir(), &w) {
        Ok(_) => {
            crate::wsglue::names_changed(state);
            let summary = workspace::summary(&w).to_uppercase();
            toast(
                state,
                &format!("WORKSPACE {} SAVED  \u{00b7}  {}", clean.to_uppercase(), summary),
                2500,
            );
            true
        }
        Err(e) => {
            eprintln!("vaanam-rs: save workspace: {}", e);
            toast(state, "COULD NOT SAVE THE WORKSPACE", 2500);
            false
        }
    }
}

fn ensure_entry(state: &Rc<RefCell<State>>) -> gtk4::Entry {
    NAME_ENTRY.with(|cell| {
        if let Some(e) = cell.borrow().as_ref() {
            return e.clone();
        }
        let entry = gtk4::Entry::new();
        entry.add_css_class("vfb-jot");
        entry.set_width_request(420);
        entry.set_placeholder_text(Some("Name of the workspace, then Enter"));
        entry.set_halign(gtk4::Align::Center);
        entry.set_valign(gtk4::Align::Start);
        entry.set_margin_top(60);
        entry.set_visible(false);
        let weak = Rc::downgrade(state);
        entry.connect_activate(move |e| {
            crate::crash::guard("activate", || {
                let text = e.text().to_string();
                let what = ASK.with(|c| c.borrow_mut().take());
                let Some(st) = weak.upgrade() else {
                    return;
                };
                match what {
                    None | Some(Ask::Save) => handle_save(&st, &text),
                    Some(Ask::Rename(old)) => handle_rename(&st, &old, &text),
                    Some(Ask::Delete(name)) => {
                        if too_soon() {
                            ASK.with(|c| *c.borrow_mut() = Some(Ask::Delete(name)));
                            return;
                        }
                        do_delete(&st, &name);
                        close_entry(&st);
                    }
                    Some(Ask::Replace { name, from }) => {
                        if too_soon() {
                            ASK.with(|c| {
                                *c.borrow_mut() = Some(Ask::Replace { name, from });
                            });
                            return;
                        }
                        match from {
                            None => {
                                let _ = save_as(&st, &name);
                            }
                            Some(old) => do_rename(&st, &old, &name),
                        }
                        close_entry(&st);
                    }
                }
            });
        });
        let weak2 = Rc::downgrade(state);
        let key = gtk4::EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key.connect_key_pressed(move |_, keyval, _keycode, _mods| {
            crate::crash::guard("key_pressed", || {
                if keyval == gtk4::gdk::Key::Escape {
                    if let Some(st) = weak2.upgrade() {
                        close_entry(&st);
                    } else {
                        ASK.with(|c| *c.borrow_mut() = None);
                        ASK_AT.with(|c| c.set(None));
                        let entry = NAME_ENTRY.with(|c| c.borrow().clone());
                        if let Some(e) = entry {
                            e.set_visible(false);
                            e.set_editable(true);
                        }
                    }
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            })
            .unwrap_or(glib::Propagation::Proceed)
        });
        entry.add_controller(key);
        let overlay = state.borrow().overlay.clone();
        overlay.add_overlay(&entry);
        *cell.borrow_mut() = Some(entry.clone());
        entry
    })
}

/// Ask for the name of a workspace.
pub(crate) fn ask_name(state: &Rc<RefCell<State>>) {
    ask(state, Ask::Save);
}

/// True while the name field is visible.
pub(crate) fn naming() -> bool {
    NAME_ENTRY.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|e| gtk4::prelude::WidgetExt::is_visible(e))
            .unwrap_or(false)
    })
}

/// Open a saved workspace in new windows.
pub(crate) fn open(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let Some(w) = workspace::load(&focus_data_dir(), name) else {
        toast(state, &format!("NO WORKSPACE {}", name.to_uppercase()), 2500);
        return false;
    };
    if std::env::var("VAANAM_NEW_WINDOW_DRY").ok().as_deref() == Some("1") {
        println!("WORKSPACE-OPEN name={} windows={}", w.name, w.windows.len());
        return true;
    }
    for i in 0..w.windows.len() {
        let args = vec![
            "--workspace".to_string(),
            format!("{}#{}", w.name, i),
        ];
        let (script, out) = child_script_out(i);
        if !start_self(state, &args, script, out) {
            return false;
        }
    }
    true
}

fn child_script_out(index: usize) -> (Option<String>, Option<PathBuf>) {
    let script = std::env::var("VAANAM_TAKE_SCRIPT").ok();
    let out = std::env::var("VAANAM_TAKE_OUT")
        .ok()
        .map(|p| PathBuf::from(format!("{}.{}", p, index)));
    (script, out)
}

/// Restore one window of a workspace at the start of this process.
pub(crate) fn open_here(state: &Rc<RefCell<State>>, arg: &str) -> bool {
    let (name, index) = workspace::split_arg(arg);
    let Some(w) = workspace::load(&focus_data_dir(), &name) else {
        eprintln!("vaanam-rs: no workspace {}", name);
        return false;
    };
    if index >= w.windows.len() {
        return false;
    }
    if !arg.contains('#') && w.windows.len() > 1 {
        for i in 1..w.windows.len() {
            let args = vec![
                "--workspace".to_string(),
                format!("{}#{}", w.name, i),
            ];
            let (script, out) = child_script_out(i);
            let _ = start_self(state, &args, script, out);
        }
    }
    let win = &w.windows[index];
    let mut opened: Vec<(usize, usize)> = Vec::new();
    for (t, tab) in win.session.tabs.iter().enumerate() {
        if let Some(id) = restore_tab(state, tab, 0, 0, &[], &mut Vec::new()) {
            opened.push((t, id));
        }
    }
    if let Some((_, id)) = opened.iter().find(|(t, _)| *t == win.session.active_tab) {
        switch_to_tab(state, *id);
    }
    if let Some((width, height)) = win.session.width.zip(win.session.height) {
        let w = width.clamp(320, 10000);
        let h = height.clamp(320, 10000);
        let window = state.borrow().window.clone();
        window.set_default_size(w, h);
    }
    if win.session.maximized {
        let window = state.borrow().window.clone();
        window.maximize();
    }
    for (t, id) in &opened {
        let terms: Vec<Rc<Term>> = {
            let s = state.borrow();
            match find_tab_index(&s, *id) {
                Some(i) => s.tabs[i].panes.terms(),
                None => continue,
            }
        };
        if let Some(row) = win.lines.get(*t) {
            for (i, term) in terms.iter().enumerate() {
                if let Some(line) = row.get(i).and_then(|v| v.clone()) {
                    propose(term, line);
                }
            }
        }
    }
    true
}

fn propose(term: &Rc<Term>, line: String) {
    let weak = Rc::downgrade(term);
    let mut round = 0u32;
    let start = std::time::Instant::now();
    crate::timers::timeout_add_local(Duration::from_millis(300), move || {
        round += 1;
        let Some(t) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if round > 60 {
            return glib::ControlFlow::Break;
        }
        let typed = t.typed_line();
        if let Some(s) = typed {
            if !s.is_empty() {
                return glib::ControlFlow::Break;
            }
        }
        let ready = t.at_local_shell()
            && (t.log().prompt_rows_len() > 0 || start.elapsed() >= Duration::from_millis(2400));
        if ready {
            let clean = voiceplan::clean_line(&line);
            t.set_prompt_text(&clean);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

/// Entries for the one bar: saved workspaces.
pub(crate) fn bar_entries() -> Vec<omni::Entry> {
    let items = workspace::list(&focus_data_dir());
    let mut out: Vec<omni::Entry> = Vec::new();
    for (name, detail) in &items {
        out.push(omni::Entry {
            what: omni::What::Action,
            id: format!("workspace:{}", name),
            title: format!("Open workspace {}", name),
            detail: detail.clone(),
            t: 0,
            uses: 0,
        });
    }
    for (name, detail) in &items {
        out.push(omni::Entry {
            what: omni::What::Action,
            id: format!("workspace-rename:{}", name),
            title: format!("Rename workspace {}", name),
            detail: String::new(),
            t: 0,
            uses: 0,
        });
        out.push(omni::Entry {
            what: omni::What::Action,
            id: format!("workspace-delete:{}", name),
            title: format!("Delete workspace {}", name),
            detail: detail.clone(),
            t: 0,
            uses: 0,
        });
    }
    out
}

/// True for the ids this file handles.
pub(crate) fn is_mine(id: &str) -> bool {
    id == "tab-window"
        || id == "tab-to-window"
        || id == "save-workspace"
        || id.starts_with("workspace:")
        || id.starts_with("workspace-rename:")
        || id.starts_with("workspace-delete:")
}

/// Run an action of this file.
pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if !is_mine(id) {
        return false;
    }
    println!("ACTION {}", id);
    match id {
        "tab-window" => action_tab_window(state),
        "tab-to-window" => action_tab_to_window(state),
        "save-workspace" => ask_name(state),
        _ => {
            if let Some(name) = id.strip_prefix("workspace:") {
                let _ = open(state, name);
            } else if let Some(name) = id.strip_prefix("workspace-rename:") {
                if !workspace::exists(&focus_data_dir(), name) {
                    toast(state, &format!("NO WORKSPACE {}", name.to_uppercase()), 2500);
                } else {
                    ask(state, Ask::Rename(name.to_string()));
                }
            } else if let Some(name) = id.strip_prefix("workspace-delete:") {
                if !workspace::exists(&focus_data_dir(), name) {
                    toast(state, &format!("NO WORKSPACE {}", name.to_uppercase()), 2500);
                } else {
                    ask(state, Ask::Delete(name.to_string()));
                }
            }
        }
    }
    true
}

/// Script steps for tests.
pub(crate) fn script(state: &Rc<RefCell<State>>, step: &str) -> bool {
    if step == "windows?" {
        println!("WINDOWS others={}", handoff::others().len());
        return true;
    }
    if let Some(name) = step.strip_prefix("workspace-save:") {
        let _ = save_as(state, name);
        return true;
    }
    if step == "workspaces?" {
        let items: Vec<String> = workspace::list(&focus_data_dir())
            .into_iter()
            .map(|(n, d)| format!("{} [{}]", n, d))
            .collect();
        println!("WORKSPACES {}", items.join(" | "));
        return true;
    }
    if let Some(rest) = step.strip_prefix("pull:") {
        let mut parts = rest.split(':');
        let Some(pid_s) = parts.next() else { return true };
        let Some(tab_s) = parts.next() else { return true };
        if let (Ok(pid), Ok(tab)) = (pid_s.parse::<i32>(), tab_s.parse::<usize>()) {
            let _ = pull(state, pid, tab);
        }
        return true;
    }
    if let Some(text) = step.strip_prefix("drop-tab:") {
        let _ = on_drop(state, text);
        return true;
    }
    if step == "focus-terminal" {
        focus_focus_terminal(state);
        return true;
    }
    if step == "jot?" {
        let entry = state.borrow().focus_jot_entry.clone();
        println!("JOT open={}", gtk4::prelude::WidgetExt::is_visible(&entry));
        return true;
    }
    if step == "naming?" {
        println!("NAMING {}", naming());
        return true;
    }
    if step == "asks?" {
        let open = naming();
        let kind = ASK.with(|c| ask_kind(&c.borrow()));
        let text = NAME_ENTRY.with(|c| {
            c.borrow()
                .as_ref()
                .map(|e| e.text().to_string())
                .unwrap_or_default()
        });
        println!("ASKS open={} kind={} text=\"{}\"", open, kind, text);
        return true;
    }
    if step == "asks:enter" {
        if naming() {
            let entry = NAME_ENTRY.with(|c| c.borrow().clone());
            if let Some(e) = entry {
                e.emit_activate();
            }
        }
        return true;
    }
    if step == "asks:esc" {
        close_entry(state);
        return true;
    }
    if let Some(text) = step.strip_prefix("name:") {
        let entry = ensure_entry(state);
        entry.set_text(text);
        entry.emit_activate();
        return true;
    }
    if let Some(rest) = step.strip_prefix("window:") {
        let mut parts = rest.split('x');
        let w = parts.next().and_then(|s| s.parse::<i32>().ok());
        let h = parts.next().and_then(|s| s.parse::<i32>().ok());
        match (w, h) {
            (Some(w), Some(h)) if (200..=4000).contains(&w) && (200..=4000).contains(&h) => {
                let window = state.borrow().window.clone();
                window.set_default_size(w, h);
                println!("WINDOW {}x{}", w, h);
            }
            _ => println!("WINDOW bad"),
        }
        return true;
    }
    quickglue::script(state, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_texts() {
        assert_eq!(
            question_text(&Ask::Delete("work".into())),
            "Delete workspace work?  Enter = delete, Esc = keep it"
        );
        assert_eq!(
            question_text(&Ask::Replace {
                name: "work".into(),
                from: None
            }),
            "Workspace work exists.  Enter = replace it, Esc = keep it"
        );
        assert_eq!(
            question_text(&Ask::Replace {
                name: "work".into(),
                from: Some("old".into())
            }),
            "Workspace work exists.  Enter = replace it, Esc = keep it"
        );
        assert_eq!(question_text(&Ask::Save), "");
        assert_eq!(question_text(&Ask::Rename("old".into())), "");
    }
}
