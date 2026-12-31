use super::*;

use crate::crash;
use crate::place;
use crate::term::Term;
use crate::timers;

/// Returns the line to write into a new local shell when the pane is far.
pub(crate) fn far_line(term: &Rc<Term>) -> Option<String> {
    let place = term.place();
    let far = place.far()?;
    place::new_line(far)
}

/// Writes `line` to the prompt of a new local shell, never with Enter.
/// Polls every 100 ms for at most 10 s.
pub(crate) fn write_when_ready(term: &Rc<Term>, line: String) {
    if line.chars().any(|c| c.is_control()) {
        return;
    }
    let weak = Rc::downgrade(term);
    let mut ticks: u32 = 0;
    let mut blank_streak: u32 = 0;
    let source = timers::timeout_add_local(Duration::from_millis(100), move || {
        let term = match weak.upgrade() {
            Some(t) => t,
            None => return glib::ControlFlow::Break,
        };
        ticks += 1;
        if ticks > 100 {
            return glib::ControlFlow::Break;
        }
        let ready = crash::guard("remoteglue ready", || {
            term.at_local_shell()
                && term.ghost().prompt_text().is_some()
                && term.typed_line().map_or(false, |s| s.trim().is_empty())
        })
        .unwrap_or(false);
        // The user typed something already: stop at once, do not write later.
        let typed = crash::guard("remoteglue typed", || term.typed_line()).flatten();
        match typed {
            Some(s) if !s.trim().is_empty() => return glib::ControlFlow::Break,
            _ => {}
        }
        if !ready {
            blank_streak = 0;
            return glib::ControlFlow::Continue;
        }
        blank_streak += 1;
        if blank_streak < 2 {
            return glib::ControlFlow::Continue;
        }
        // Check again right before writing.
        let typed = crash::guard("remoteglue typed", || term.typed_line()).flatten();
        match typed {
            Some(s) if s.trim().is_empty() => {
                crash::guard("remoteglue feed", || term.feed_text(&line));
                glib::ControlFlow::Break
            }
            Some(_) => glib::ControlFlow::Break,
            None => glib::ControlFlow::Break,
        }
    });
    // The source removes itself on Break; no need to store it.
    let _ = source;
}

/// Carries a line to a new pane.
pub(crate) fn carry(line: Option<String>, new: &Rc<Term>) {
    if let Some(line) = line {
        write_when_ready(new, line);
    }
}

/// One line for scripts: `PLACE local folder=/x` or `PLACE far host=...`.
pub(crate) fn place_line(state: &Rc<RefCell<State>>) -> String {
    let term = active_term(state);
    let term = match term {
        Some(t) => t,
        None => return "PLACE -".to_string(),
    };
    match term.place() {
        place::Place::Local(folder) => {
            let folder = folder.unwrap_or_default();
            format!("PLACE local folder={}", folder)
        }
        place::Place::Far(far) => {
            let hop = far.hop.as_deref().unwrap_or("-");
            let folder = far.path.as_deref().unwrap_or("-");
            let via = format!("{:?}", far.via);
            let title = place::title(&far);
            format!(
                "PLACE far host={} hop={} folder={} via={} title=\"{}\"",
                far.host, hop, folder, via, title
            )
        }
    }
}

/// Put the line of `farhook::teach_line` on the prompt of the active pane, never with Enter.
pub(crate) fn teach(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO PANE", 2500);
            return;
        }
    };
    let panes = match panes::home_of(&term) {
        Some(p) => p,
        None => {
            toast(state, "NO PANE", 2500);
            return;
        }
    };
    if panes.broadcast() {
        toast(state, "TYPING GOES TO ALL PANES NOW", 2500);
        return;
    }
    let far = term.place().far().is_some();
    if !far && crate::os::foreground_pid(term.pid()) == Some(term.pid()) && term.log().active() {
        toast(state, "THIS SHELL KNOWS VAANAM ALREADY", 2500);
        return;
    }
    if !term.takes_a_line() && !far {
        toast(state, "A PROGRAM IS RUNNING IN THIS PANE", 2500);
        return;
    }
    let sh = if !far {
        match os::foreground_name(term.pid()) {
            Some(name) if name.trim_start_matches('-') != "tmux" => farhook::sh_of(&name),
            _ => None,
        }
    } else {
        None
    };
    let line = farhook::teach_line(sh);
    term.set_taught();
    term.feed_text(&line);
    toast(
        state,
        "READ THE LINE  \u{00b7}  ENTER LOADS IT INTO THIS SHELL ONLY",
        2500,
    );
}

/// When the pane is far, toast a message and return true.
pub(crate) fn refuse_far(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> bool {
    let far = match term.place().far() {
        Some(f) => f.clone(),
        None => return false,
    };
    let host = far.host.to_uppercase();
    let msg = format!("THIS FILE IS ON {}", host);
    toast(state, &msg, 2500);
    true
}
