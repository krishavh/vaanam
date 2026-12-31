//! The update button of the window: sees that a newer version is there, installs it, and starts the
//! window again with the same shells (anchor.rs), so that nothing that runs has to stop.
//!
//! Once a day it asks GitHub for the number of the newest release. The question says nothing about
//! the person or the computer. `"update_check": false` switches it off; a press asks in any case.

use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Phase {
    /// Nothing newer is known.
    Idle,
    /// This version can be installed.
    New(String),
    /// The installer works in a tab.
    Running(String),
    /// The new version is on the disk; this window is still the old one.
    Restart(String),
}

pub(crate) struct Update {
    phase: RefCell<Phase>,
    tab: Cell<Option<usize>>,
    disk: Cell<Option<std::time::SystemTime>>,
    asking: Cell<bool>,
    started: Cell<bool>,
}

impl Update {
    pub(crate) fn new() -> Self {
        Update {
            phase: RefCell::new(Phase::Idle),
            tab: Cell::new(None),
            disk: Cell::new(None),
            asking: Cell::new(false),
            started: Cell::new(false),
        }
    }
}

/// The words on the button. None = the small arrow only.
pub(crate) fn words(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Idle => None,
        Phase::New(v) => Some(format!("Update to {}", v)),
        Phase::Running(_) => Some("Updating\u{2026}".to_string()),
        Phase::Restart(v) => Some(format!("Restart to {}", v)),
    }
}

fn tip(phase: &Phase) -> String {
    match phase {
        Phase::Idle => format!("Vaanam {}: look for an update", env!("CARGO_PKG_VERSION")),
        Phase::New(v) => format!("Install Vaanam {}. Your work goes on.", v),
        Phase::Running(v) => format!("Vaanam {} is being installed in a tab", v),
        Phase::Restart(_) => "Start the new version now. Your tabs, shells and programs go on.".to_string(),
    }
}

fn phase(state: &Rc<RefCell<State>>) -> Phase {
    let s = state.borrow();
    let p = s.update.phase.borrow().clone();
    p
}

pub(crate) fn set(state: &Rc<RefCell<State>>, new: Phase) {
    let bar = {
        let s = state.borrow();
        *s.update.phase.borrow_mut() = new.clone();
        s.topbar.clone()
    };
    bar.set_update(words(&new).as_deref(), &tip(&new), matches!(new, Phase::Running(_)));
}

fn disk_time() -> Option<std::time::SystemTime> {
    std::fs::metadata(os::exe().ok()?).ok()?.modified().ok()
}

/// Run `work` in a thread and give its answer to `then` on the thread of the window.
fn ask<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(T) + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    let mut then = Some(then);
    crate::timers::timeout_add_local(Duration::from_millis(150), move || match rx.try_recv() {
        Ok(v) => {
            if let Some(f) = then.take() {
                f(v);
            }
            glib::ControlFlow::Break
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(_) => glib::ControlFlow::Break,
    });
}

/// Called once per window. `quiet` = a scripted run: nothing is asked by itself.
pub(crate) fn start(state: &Rc<RefCell<State>>, quiet: bool) {
    {
        let s = state.borrow();
        if s.update.started.replace(true) {
            return;
        }
        s.update.disk.set(disk_time());
    }
    set(state, Phase::Idle);
    if quiet {
        return;
    }
    let st = state.clone();
    crate::timers::timeout_add_local_once(Duration::from_secs(8), move || look(&st, false));
    let st = state.clone();
    let mut round = 0u32;
    crate::timers::timeout_add_local(Duration::from_secs(2), move || {
        round = round.wrapping_add(1);
        // Every 2 seconds while the installer works, else once a minute: did the program change?
        if round % 30 == 0 || matches!(phase(&st), Phase::Running(_)) {
            look_at_disk(&st);
        }
        if round % 1800 == 0 {
            look(&st, false); // once an hour; the answer of today is kept in a file
        }
        glib::ControlFlow::Continue
    });
}

/// A new program is in our place, from the button or from another window.
fn look_at_disk(state: &Rc<RefCell<State>>) {
    let now = disk_time();
    let (changed, tab) = {
        let s = state.borrow();
        (now.is_some() && now != s.update.disk.get(), s.update.tab.get())
    };
    if changed {
        state.borrow().update.disk.set(now);
        let st = state.clone();
        ask(update::on_disk, move |v| {
            if let Some(v) = v {
                if update::newer(&v) && phase(&st) != Phase::Restart(v.clone()) {
                    set(&st, Phase::Restart(v.clone()));
                    toast(&st, &format!("VAANAM {} IS INSTALLED  \u{00b7}  PRESS RESTART, YOUR SHELLS GO ON", v), 8000);
                }
            }
        });
        return;
    }
    // The tab of the installer is closed and nothing changed: offer it again.
    if let Phase::Running(v) = phase(state) {
        let open = tab.is_some_and(|id| find_tab_index(&state.borrow(), id).is_some());
        if !open {
            set(state, Phase::New(v));
        }
    }
}

/// Ask for the newest version. `pressed`: the person wants to know now, and installs what is there.
fn look(state: &Rc<RefCell<State>>, pressed: bool) {
    let on = state.borrow().cfg.update_check;
    if !pressed && (!on || phase(state) != Phase::Idle) {
        return;
    }
    if state.borrow().update.asking.replace(true) {
        return;
    }
    let st = state.clone();
    ask(
        move || update::newest(pressed),
        move |found| {
            st.borrow().update.asking.set(false);
            match found {
                Ok(v) if update::newer(&v) => {
                    set(&st, Phase::New(v));
                    if pressed {
                        install(&st);
                    }
                }
                Ok(_) if pressed => toast(&st, &format!("VAANAM {} IS THE NEWEST VERSION", env!("CARGO_PKG_VERSION")), 3500),
                Err(_) if pressed => toast(&st, "NO ANSWER FROM GITHUB  \u{00b7}  TRY AGAIN LATER", 3500),
                _ => {}
            }
        },
    );
}

fn install(state: &Rc<RefCell<State>>) {
    let Phase::New(v) = phase(state) else { return };
    match os::exe() {
        Ok(exe) => {
            let line = [exe.to_string_lossy().into_owned(), "--update".into(), "tab".into()];
            let id = add_tab(state, None, Some(&exec_line(&line)));
            state.borrow().update.tab.set(Some(id));
            set(state, Phase::Running(v));
        }
        Err(e) => {
            eprintln!("vaanam-rs: update: {}", e);
            toast(state, "COULD NOT START THE UPDATE", 2500);
        }
    }
}

/// The button, the menu and the one bar all come here.
pub(crate) fn press(state: &Rc<RefCell<State>>) {
    println!("ACTION update");
    match phase(state) {
        Phase::Idle => {
            toast(state, "LOOKING FOR AN UPDATE\u{2026}", 2500);
            look(state, true);
        }
        Phase::New(_) => install(state),
        Phase::Running(_) => {
            let tab = state.borrow().update.tab.get();
            if let Some(id) = tab {
                switch_to_tab(state, id);
            }
        }
        Phase::Restart(_) => restart(state),
    }
}

thread_local! {
    static WAITING: Cell<bool> = Cell::new(false);
}

/// End this window and start the new version. The anchor keeps the shells in between.
pub(crate) fn restart(state: &Rc<RefCell<State>>) {
    if WAITING.with(|c| c.get()) {
        return;
    }
    let exe = match os::exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("vaanam-rs: restart: {}", e);
            return;
        }
    };
    // The tab of the installer waits for Enter only.
    let (tab, tabs) = {
        let s = state.borrow();
        (s.update.tab.get(), s.tabs.len())
    };
    if let Some(id) = tab.filter(|_| tabs > 1) {
        close_tab_by_id(state, id);
    }
    let live = anchor::on();
    let terms = all_terms(state);
    if !live {
        // Without the anchor the shells end: the same question as for closing the window.
        if !close_guard(state, "restart".to_string(), &terms) {
            return;
        }
    }
    if terms.is_empty() {
        restart_now(state, &exe, live, &terms);
        return;
    }
    WAITING.with(|c| c.set(true));
    let decided = Rc::new(Cell::new(false));
    let answered = Rc::new(Cell::new(0usize));
    let total = terms.len();
    let st = state.clone();
    let exe_c = exe.clone();
    let terms_c = terms.clone();
    let finish = move || {
        if decided.replace(true) {
            return;
        }
        restart_now(&st, &exe_c, live, &terms_c);
        WAITING.with(|c| c.set(false));
    };
    let finish = Rc::new(finish);
    for term in &terms {
        let f = finish.clone();
        let answered_c = answered.clone();
        term.settle(Box::new(move |_ok| {
            crate::crash::guard("restart", || {
                let n = answered_c.get() + 1;
                answered_c.set(n);
                if n == total {
                    f();
                }
            });
        }));
    }
    let f_timeout = finish.clone();
    crate::timers::timeout_add_local_once(Duration::from_millis(800), move || {
        crate::crash::guard("restart", || {
            f_timeout();
        });
    });
}

fn restart_now(
    state: &Rc<RefCell<State>>,
    exe: &std::path::Path,
    live: bool,
    terms: &[Rc<Term>],
) {
    if owns_session(state) {
        save_session(state);
    }
    state.borrow().focus.borrow_mut().save();
    let _ = std::fs::write(update::mark_path(), env!("CARGO_PKG_VERSION"));
    if let Err(e) = update::start_after_us(exe) {
        for term in terms {
            term.unsettle();
        }
        eprintln!("vaanam-rs: restart: {}", e);
        toast(state, "COULD NOT START THE NEW VERSION  \u{00b7}  THIS WINDOW STAYS", 4000);
        return;
    }
    if !live {
        anchor::bye();
    } else {
        crate::logglue::bye();
    }
    crate::handoff::remove_own();
    crate::ctlsock::remove_own();
    // No BYE and no exit handlers: for the anchor the window is gone, and it keeps the shells.
    // SAFETY: ends this process.
    unsafe { libc::_exit(0) }
}

pub(crate) fn state_line(state: &Rc<RefCell<State>>) -> String {
    format!("UPDATE phase={:?} words={}", phase(state), words(&phase(state)).unwrap_or_else(|| "-".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_what_a_press_does() {
        assert_eq!(words(&Phase::Idle), None);
        assert_eq!(words(&Phase::New("1.2.3".into())).as_deref(), Some("Update to 1.2.3"));
        assert_eq!(words(&Phase::Restart("1.2.3".into())).as_deref(), Some("Restart to 1.2.3"));
        assert!(tip(&Phase::Idle).contains(env!("CARGO_PKG_VERSION")));
    }
}
