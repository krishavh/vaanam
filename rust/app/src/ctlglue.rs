use super::*;
use serde_json::Value;

thread_local! {
    static CTL: RefCell<CtlState> = RefCell::new(CtlState::new());
}

struct CtlState {
    state: Weak<RefCell<State>>,
    server: Option<ctlsock::Server>,
    rate: ctlproto::Rate,
    sign: Option<gtk4::Label>,
    sign_gen: u64,
    touched: Option<Instant>,
    done: u64,
    refused: u64,
    last: String,
    last_level: Option<ctlproto::Level>,
    wrote: Option<(i32, Instant)>,
    started: Instant,
}

impl CtlState {
    fn new() -> Self {
        CtlState {
            state: Weak::new(),
            server: None,
            rate: ctlproto::Rate::new(),
            sign: None,
            sign_gen: 0,
            touched: None,
            done: 0,
            refused: 0,
            last: String::new(),
            last_level: None,
            wrote: None,
            started: Instant::now(),
        }
    }
}

fn raise_text(level: ctlproto::Level) -> Option<&'static str> {
    match level {
        ctlproto::Level::Off => None,
        ctlproto::Level::Look => Some("SCRIPTS MAY NOW: LOOK"),
        ctlproto::Level::Write => Some("SCRIPTS MAY NOW: WRITE"),
        ctlproto::Level::Run => Some("SCRIPTS MAY NOW: RUN COMMANDS"),
    }
}

fn sign_text(name: &str) -> String {
    if name == "text" {
        "\u{25cf}  A SCRIPT READS THIS WINDOW".to_string()
    } else {
        format!(
            "\u{25cf}  A SCRIPT CONTROLS THIS WINDOW  \u{00b7}  {}",
            name.to_uppercase().replace('-', " ")
        )
    }
}

fn trim_trailing_blank_lines(s: &str) -> String {
    let mut lines: Vec<&str> = s.split('\n').collect();
    while let Some(last) = lines.last() {
        if last.trim().is_empty() {
            lines.pop();
        } else {
            break;
        }
    }
    lines.join("\n")
}

fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".to_string())
}

fn mark_done(name: &str) {
    CTL.with(|c| {
        let mut c = c.borrow_mut();
        c.done = c.done.saturating_add(1);
        c.last = name.to_string();
    });
}

fn mark_refused() {
    CTL.with(|c| {
        let mut c = c.borrow_mut();
        c.refused = c.refused.saturating_add(1);
    });
}

fn touch() {
    CTL.with(|c| {
        c.borrow_mut().touched = Some(Instant::now());
    });
}

fn just_wrote(last: Option<(i32, Duration)>, pid: i32) -> bool {
    match last {
        Some((p, since)) => p == pid && since < Duration::from_millis(1500),
        None => false,
    }
}

fn remember_wrote(pid: i32) {
    CTL.with(|c| {
        c.borrow_mut().wrote = Some((pid, Instant::now()));
    });
}

fn forget_wrote(pid: i32) {
    CTL.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((p, _)) = c.wrote {
            if p == pid {
                c.wrote = None;
            }
        }
    });
}

fn show_sign(text: String) {
    let label = CTL.with(|c| c.borrow().sign.clone());
    let Some(label) = label else {
        return;
    };
    let gen = CTL.with(|c| {
        let mut c = c.borrow_mut();
        c.sign_gen = c.sign_gen.wrapping_add(1);
        c.sign_gen
    });
    label.set_text(&text);
    label.set_visible(true);
    let label_c = label.clone();
    crate::timers::timeout_add_local_once(Duration::from_millis(5000), move || {
        let same = CTL.with(|c| c.borrow().sign_gen == gen);
        if same {
            label_c.set_visible(false);
        }
    });
}

fn done(state: &Rc<RefCell<State>>, name: &str, sign: bool) {
    mark_done(name);
    if sign {
        show_sign(sign_text(name));
    }
    let _ = state;
}

fn send_refusal(answer: &ctlsock::Answer, code: &'static str, text: impl Into<String>) {
    answer.send(ctlproto::no(&ctlproto::refuse(code, text)));
}

fn send_result(answer: &ctlsock::Answer, res: Result<Value, ctlproto::Refusal>) {
    match res {
        Ok(v) => answer.send(ctlproto::ok(v)),
        Err(r) => answer.send(ctlproto::no(&r)),
    }
}

fn later<F>(limit: Duration, answer: ctlsock::Answer, mut f: F)
where
    F: FnMut() -> Option<Result<Value, ctlproto::Refusal>> + 'static,
{
    if let Some(res) = f() {
        if res.is_err() {
            mark_refused();
        }
        send_result(&answer, res);
        return;
    }
    if answer.gone() {
        return;
    }
    let start = Instant::now();
    crate::timers::timeout_add_local(Duration::from_millis(80), move || {
        if answer.gone() {
            return glib::ControlFlow::Break;
        }
        if !limit.is_zero() && start.elapsed() >= limit {
            mark_refused();
            answer.send(ctlproto::no(&ctlproto::refuse("timeout", "the time is over")));
            return glib::ControlFlow::Break;
        }
        match f() {
            Some(res) => {
                if res.is_err() {
                    mark_refused();
                }
                send_result(&answer, res);
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Continue,
        }
    });
}

fn all_panes(state: &Rc<RefCell<State>>) -> Vec<(usize, Rc<PaneTree>, Rc<Term>)> {
    let s = state.borrow();
    let mut v = Vec::new();
    for t in s.tabs.iter() {
        for term in t.panes.terms() {
            v.push((t.id, t.panes.clone(), term));
        }
    }
    v
}

fn find_pane_by_pid(state: &Rc<RefCell<State>>, pid: i32) -> Option<(usize, Rc<PaneTree>, Rc<Term>)> {
    for (tab_id, panes, term) in all_panes(state) {
        if term.pid() == pid {
            return Some((tab_id, panes, term));
        }
    }
    None
}

fn active_pane_info(state: &Rc<RefCell<State>>) -> Option<(usize, Rc<PaneTree>, Rc<Term>)> {
    let s = state.borrow();
    let t = active_tab(&s)?;
    let panes = t.panes.clone();
    let term = panes.active();
    Some((t.id, panes, term))
}

fn find_pane(
    state: &Rc<RefCell<State>>,
    pane: Option<i32>,
    own: Option<i32>,
) -> Result<(usize, Rc<PaneTree>, Rc<Term>), ctlproto::Refusal> {
    if let Some(id) = pane {
        return find_pane_by_pid(state, id)
            .ok_or_else(|| ctlproto::refuse("notfound", format!("no pane {}", id)));
    }
    if let Some(id) = own {
        if let Some(found) = find_pane_by_pid(state, id) {
            return Ok(found);
        }
    }
    active_pane_info(state).ok_or_else(|| ctlproto::refuse("notfound", "no active pane"))
}

fn pane_alive(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> bool {
    all_panes(state).iter().any(|(_, _, t)| Rc::ptr_eq(t, term))
}

pub(crate) fn ready(
    state: &Rc<RefCell<State>>,
    panes: &Rc<PaneTree>,
    term: &Rc<Term>,
) -> Result<(), &'static str> {
    if crate::textglue::copy_on(state, term) {
        return Err("the user reads in this pane (copy mode)");
    }
    if panes.broadcast() {
        return Err("typing goes to all panes of this tab now");
    }
    if !term.at_local_shell() {
        return Err("the pane does not wait at a shell prompt");
    }
    let log = term.log();
    if !log.active() || log.running().is_some() {
        return Err("the pane does not wait at a shell prompt");
    }
    drop(log);
    if term.ghost().prompt_text().is_none() {
        return Err("the pane does not wait at a shell prompt");
    }
    match term.typed_line() {
        Some(line) if line.trim().is_empty() => {
            let last = CTL.with(|c| c.borrow().wrote).map(|(p, t)| (p, t.elapsed()));
            if just_wrote(last, term.pid()) {
                return Err("something stands on the prompt already");
            }
            Ok(())
        }
        Some(_) => Err("something stands on the prompt already"),
        None => Err("something stands on the prompt already"),
    }
}

fn tab_exists(state: &Rc<RefCell<State>>, id: usize) -> bool {
    let s = state.borrow();
    find_tab_index(&s, id).is_some()
}

fn exit_seconds(last: Option<&cmdlog::Rec>) -> (Option<i32>, Option<f64>) {
    let exit = last.and_then(|r| r.exit);
    let seconds = last.and_then(|r| {
        if r.ms < 0 {
            None
        } else {
            Some(r.ms as f64 / 1000.0)
        }
    });
    (exit, seconds)
}

fn outcome(term: &Rc<Term>, pane: i32) -> Value {
    let log = term.log();
    let (exit, seconds) = exit_seconds(log.last());
    serde_json::json!({
        "pane": pane,
        "exit": exit,
        "seconds": seconds
    })
}

enum Placed {
    Put,
    Ran,
    Held,
}

fn place(state: &Rc<RefCell<State>>, term: &Rc<Term>, line: &str, enter: bool) -> Placed {
    if !enter {
        term.feed_text(line);
        touch();
        toast(
            state,
            "A SCRIPT WROTE ON THE PROMPT  \u{00b7}  ENTER RUNS IT",
            4000,
        );
        remember_wrote(term.pid());
        return Placed::Put;
    }
    term.clear_risk();
    let held = term.check_risk(line);
    term.clear_risk();
    if held {
        term.feed_text(line);
        touch();
        toast(
            state,
            "A SCRIPT WROTE ON THE PROMPT  \u{00b7}  ENTER RUNS IT",
            4000,
        );
        remember_wrote(term.pid());
        Placed::Held
    } else {
        term.feed_text(line);
        term.feed_text("\n");
        forget_wrote(term.pid());
        Placed::Ran
    }
}

fn soon(limit: Duration, mut f: impl FnMut() -> bool + 'static) {
    if f() {
        return;
    }
    let start = Instant::now();
    crate::timers::timeout_add_local(Duration::from_millis(80), move || {
        if f() {
            return glib::ControlFlow::Break;
        }
        if !limit.is_zero() && start.elapsed() >= limit {
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn quiet_now(state: &Rc<RefCell<State>>) -> bool {
    let last = state.borrow().focus_last_input.get();
    last.elapsed() >= Duration::from_secs(2)
}

fn level_now(state: &Rc<RefCell<State>>) -> ctlproto::Level {
    let s = state.borrow();
    ctlproto::Level::parse(&s.cfg.control)
}

fn still(state: &Rc<RefCell<State>>, need: ctlproto::Level) -> Result<(), ctlproto::Refusal> {
    if level_now(state) < need {
        Err(ctlproto::refuse("refused", "control was turned down"))
    } else {
        Ok(())
    }
}

fn own_pane_id(state: &Rc<RefCell<State>>, peer_pid: i32) -> Option<i32> {
    let sid = unsafe { libc::getsid(peer_pid) };
    if sid <= 0 {
        return None;
    }
    find_pane_by_pid(state, sid).map(|(_, _, t)| t.pid())
}

fn set_tab_name(state: &Rc<RefCell<State>>, tab_id: usize, text: &str) {
    let name = if text.is_empty() { None } else { Some(text) };
    let sv = state.borrow().strip_view.clone();
    sv.set_name(tab_id, name);
    let mut s = state.borrow_mut();
    if let Some(t) = s.tabs.iter_mut().find(|t| t.id == tab_id) {
        t.name = name.map(|s| s.to_string());
    }
}

fn tab_of_term(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> Option<usize> {
    let s = state.borrow();
    for t in s.tabs.iter() {
        if t.panes.terms().iter().any(|x| Rc::ptr_eq(x, term)) {
            return Some(t.id);
        }
    }
    None
}

fn do_put(
    state: &Rc<RefCell<State>>,
    panes: &Rc<PaneTree>,
    term: &Rc<Term>,
    text: &str,
    own: bool,
    answer: Option<ctlsock::Answer>,
) {
    if own {
        if let Some(ans) = answer {
            let pane = term.pid();
            done(state, "put", true);
            ans.send(ctlproto::ok(serde_json::json!({"pane": pane, "queued": true})));
        }
        let state_c = state.clone();
        let panes_c = panes.clone();
        let term_c = term.clone();
        let text_c = text.to_string();
        soon(Duration::from_secs(5), move || {
            if !quiet_now(&state_c) {
                return false;
            }
            if still(&state_c, ctlproto::Level::Write).is_err() {
                return true;
            }
            if ready(&state_c, &panes_c, &term_c).is_ok() {
                let _ = place(&state_c, &term_c, &text_c, false);
                return true;
            }
            false
        });
        return;
    }
    match ready(state, panes, term) {
        Ok(()) => {
            let _ = place(state, term, text, false);
            done(state, "put", true);
            if let Some(ans) = answer {
                ans.send(ctlproto::ok(serde_json::json!({"pane": term.pid()})));
            }
        }
        Err(reason) => {
            mark_refused();
            if let Some(ans) = answer {
                send_refusal(&ans, "refused", reason);
            }
        }
    }
}

fn do_run(
    state: &Rc<RefCell<State>>,
    panes: &Rc<PaneTree>,
    term: &Rc<Term>,
    line: &str,
    wait: bool,
    timeout_ms: u64,
    own: bool,
    answer: ctlsock::Answer,
) {
    if own && wait {
        mark_refused();
        send_refusal(&answer, "refused", "a command cannot wait for its own pane");
        return;
    }
    if own {
        let pane = term.pid();
        done(state, "run", true);
        answer.send(ctlproto::ok(serde_json::json!({"pane": pane, "queued": true})));
        let state_c = state.clone();
        let panes_c = panes.clone();
        let term_c = term.clone();
        let line_c = line.to_string();
        soon(Duration::from_secs(5), move || {
            if !quiet_now(&state_c) {
                return false;
            }
            if still(&state_c, ctlproto::Level::Run).is_err() {
                return true;
            }
            if ready(&state_c, &panes_c, &term_c).is_ok() {
                let _ = place(&state_c, &term_c, &line_c, true);
                return true;
            }
            false
        });
        return;
    }
    match ready(state, panes, term) {
        Ok(()) => {
            match place(state, term, line, true) {
                Placed::Held => {
                    done(state, "run", true);
                    send_refusal(
                        &answer,
                        "refused",
                        "the command can lose data: it stands on the prompt and waits for your Enter",
                    );
                    return;
                }
                _ => {}
            }
            if wait {
                let pane = term.pid();
                let before = {
                    let log = term.log();
                    log.last().map(|r| r.n).unwrap_or(0)
                };
                done(state, "run", true);
                let weak = Rc::downgrade(term);
                let state_c = state.clone();
                let limit = if timeout_ms == 0 {
                    Duration::ZERO
                } else {
                    Duration::from_millis(timeout_ms)
                };
                later(limit, answer, move || {
                    if let Err(r) = still(&state_c, ctlproto::Level::Look) {
                        return Some(Err(r));
                    }
                    let Some(term) = weak.upgrade() else {
                        return Some(Err(ctlproto::refuse("notfound", "the pane is closed")));
                    };
                    if !pane_alive(&state_c, &term) {
                        return Some(Err(ctlproto::refuse("notfound", "the pane is closed")));
                    }
                    let log = term.log();
                    if log.running().is_some() {
                        return None;
                    }
                    let last = log.last();
                    let n = last.map(|r| r.n).unwrap_or(0);
                    if n == before {
                        return None;
                    }
                    drop(log);
                    Some(Ok(outcome(&term, pane)))
                });
            } else {
                done(state, "run", true);
                answer.send(ctlproto::ok(serde_json::json!({"pane": term.pid()})));
            }
        }
        Err(reason) => {
            mark_refused();
            send_refusal(&answer, "refused", reason);
        }
    }
}

fn do_open(
    state: &Rc<RefCell<State>>,
    text: &str,
    base: &str,
    level: ctlproto::Level,
    answer: ctlsock::Answer,
) {
    let home = home_dir();
    let tabs = match ctllayout::parse(text, base, &home) {
        Ok(t) => t,
        Err(e) => {
            mark_refused();
            send_refusal(&answer, "usage", e);
            return;
        }
    };
    if ctllayout::runs(&tabs) && level < ctlproto::Level::Run {
        mark_refused();
        send_refusal(&answer, "refused", "the layout runs commands: level run is needed");
        return;
    }
    let need = if ctllayout::runs(&tabs) {
        ctlproto::Level::Run
    } else {
        ctlproto::Level::Write
    };
    let mut missing: Vec<String> = Vec::new();
    let mut tab_ids: Vec<usize> = Vec::new();
    let mut pane_terms: Vec<Vec<Rc<Term>>> = Vec::new();
    let mut pending: Vec<(Rc<Term>, Option<String>, bool)> = Vec::new();
    for tab in tabs.iter() {
        let first = tab.panes.first();
        let first_cwd = match first.and_then(|p| p.cwd.as_ref()) {
            Some(c) if crate::disk::is_dir(c) => Some(c.clone()),
            Some(c) => {
                missing.push(c.clone());
                Some(home.clone())
            }
            None => None,
        };
        let tab_id = add_tab(state, first_cwd.as_deref(), None);
        if let Some(name) = &tab.name {
            set_tab_name(state, tab_id, name);
        }
        let panes = {
            let s = state.borrow();
            match find_tab_index(&s, tab_id) {
                Some(i) => s.tabs[i].panes.clone(),
                None => continue,
            }
        };
        if let Some(p) = first {
            if let Some(line) = &p.line {
                pending.push((panes.active(), Some(line.clone()), p.enter));
            }
        }
        for (step_i, (idx, vertical, ratio)) in tab.steps.iter().enumerate() {
            let pane_index = step_i + 1;
            let p = tab.panes.get(pane_index);
            let cwd = match p.and_then(|p| p.cwd.as_ref()) {
                Some(c) if crate::disk::is_dir(c) => Some(c.clone()),
                Some(c) => {
                    missing.push(c.clone());
                    Some(home.clone())
                }
                None => None,
            };
            let term = make_term(state, cwd.as_deref(), None);
            wire_term(state, &term);
            panes.split_at(*idx, *vertical, term.clone(), *ratio);
            if let Some(p) = p {
                if let Some(line) = &p.line {
                    pending.push((term, Some(line.clone()), p.enter));
                }
            }
        }
        panes.set_active_index(tab.active);
        pane_terms.push(panes.terms());
        tab_ids.push(tab_id);
    }
    let state_c = state.clone();
    let mut pending_c = pending;
    later(Duration::from_secs(15), answer, move || {
        let mut all_ok = true;
        for (term, line, enter) in pending_c.iter_mut() {
            if term.pid() <= 0 {
                all_ok = false;
                continue;
            }
            if let Some(l) = line.take() {
                let panes = match tab_of_term(&state_c, term) {
                    Some(tid) => {
                        let s = state_c.borrow();
                        match find_tab_index(&s, tid) {
                            Some(i) => s.tabs[i].panes.clone(),
                            None => {
                                *line = Some(l);
                                all_ok = false;
                                continue;
                            }
                        }
                    }
                    None => {
                        *line = Some(l);
                        all_ok = false;
                        continue;
                    }
                };
                if ready(&state_c, &panes, term).is_ok() {
                    if let Err(r) = still(&state_c, need) {
                        return Some(Err(r));
                    }
                    let _ = place(&state_c, term, &l, *enter);
                } else {
                    *line = Some(l);
                    all_ok = false;
                }
            }
        }
        let mut pane_ids: Vec<Vec<i32>> = Vec::new();
        for terms in pane_terms.iter() {
            let mut ids = Vec::new();
            for term in terms {
                let pid = term.pid();
                if pid <= 0 {
                    all_ok = false;
                }
                ids.push(pid);
            }
            pane_ids.push(ids);
        }
        if all_ok && pending_c.iter().all(|(_, l, _)| l.is_none()) {
            if let Some(first) = tab_ids.first() {
                switch_to_tab(&state_c, *first);
            }
            Some(Ok(serde_json::json!({
                "tabs": tab_ids,
                "panes": pane_ids,
                "missing": missing
            })))
        } else {
            None
        }
    });
}

fn when_quiet(
    state: &Rc<RefCell<State>>,
    cmd: ctlproto::Cmd,
    own: Option<i32>,
    answer: ctlsock::Answer,
) {
    let start = Instant::now();
    let state_c = state.clone();
    let mut cmd_c = Some(cmd);
    let answer_c = Rc::new(RefCell::new(Some(answer)));
    let answer_c1 = answer_c.clone();
    let mut check = move || -> Option<()> {
        let ans_ref = answer_c1.borrow();
        let ans = ans_ref.as_ref()?;
        if ans.gone() {
            drop(ans_ref);
            *answer_c1.borrow_mut() = None;
            return Some(());
        }
        if !quiet_now(&state_c) {
            return None;
        }
        let level = level_now(&state_c);
        let cmd_ref = cmd_c.as_ref()?;
        if let Err(r) = ctlproto::allowed(level, cmd_ref) {
            mark_refused();
            ans.send(ctlproto::no(&r));
            drop(ans_ref);
            *answer_c1.borrow_mut() = None;
            return Some(());
        }
        drop(ans_ref);
        let ans = answer_c1.borrow_mut().take()?;
        let cmd = cmd_c.take()?;
        act(&state_c, cmd, own, ans);
        Some(())
    };
    if check().is_some() {
        return;
    }
    crate::timers::timeout_add_local(Duration::from_millis(80), move || {
        if check().is_some() {
            return glib::ControlFlow::Break;
        }
        if start.elapsed() >= Duration::from_secs(6) {
            if let Some(ans) = answer_c.borrow_mut().take() {
                mark_refused();
                send_refusal(&ans, "busy", "the user is typing");
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

fn refresh(state: &Rc<RefCell<State>>) {
    let now = crate::config::load();
    let (control, control_text) = {
        let s = state.borrow();
        (s.cfg.control.clone(), s.cfg.control_text.clone())
    };
    if now.control != control || now.control_text != control_text {
        crate::reload::reload_config(state);
    }
}

fn on_ask(asked: ctlsock::Asked) {
    let state = match CTL.with(|c| c.borrow().state.upgrade()) {
        Some(s) => s,
        None => {
            send_refusal(&asked.answer, "nowindow", "the window is gone");
            return;
        }
    };
    refresh(&state);
    let level = {
        let s = state.borrow();
        ctlproto::Level::parse(&s.cfg.control)
    };
    if level == ctlproto::Level::Off {
        mark_refused();
        send_refusal(
            &asked.answer,
            "refused",
            "control is off: Settings, Privacy, Control from scripts",
        );
        return;
    }
    let cmd = match ctlproto::parse(&asked.line) {
        Ok(c) => c,
        Err(r) => {
            mark_refused();
            asked.answer.send(ctlproto::no(&r));
            return;
        }
    };
    if let Err(r) = ctlproto::allowed(level, &cmd) {
        mark_refused();
        asked.answer.send(ctlproto::no(&r));
        return;
    }
    if cmd.need() > ctlproto::Level::Look {
        let ok = CTL.with(|c| {
            let mut c = c.borrow_mut();
            let now = c.started.elapsed().as_millis() as u64;
            c.rate.take(now)
        });
        if !ok {
            mark_refused();
            send_refusal(&asked.answer, "busy", "too many commands");
            return;
        }
    }
    let own = own_pane_id(&state, asked.peer.pid);
    if cmd.moves_keyboard() {
        when_quiet(&state, cmd, own, asked.answer);
        return;
    }
    act(&state, cmd, own, asked.answer);
}

fn act(
    state: &Rc<RefCell<State>>,
    cmd: ctlproto::Cmd,
    own: Option<i32>,
    answer: ctlsock::Answer,
) {
    let level = level_now(state);
    let name = cmd.name();
    match cmd {
        ctlproto::Cmd::Here => {
            let window = state.borrow().window.clone();
            let focused = window.is_active();
            let v = serde_json::json!({
                "window": std::process::id(),
                "pane": own,
                "focused": focused,
                "level": level.name()
            });
            done(state, name, false);
            answer.send(ctlproto::ok(v));
        }
        ctlproto::Cmd::List => {
            let (active_id, tabs_info) = {
                let s = state.borrow();
                let active_id = s.active_id;
                let mut v = Vec::new();
                for t in s.tabs.iter() {
                    v.push((
                        t.id,
                        t.name.clone(),
                        t.title.clone(),
                        t.id == active_id,
                        t.panes.clone(),
                    ));
                }
                (active_id, v)
            };
            let mut tabs_json = Vec::new();
            for (id, name_opt, title, active, panes) in tabs_info {
                let terms = panes.terms();
                let active_idx = panes.active_index();
                let mut panes_json = Vec::new();
                for (i, term) in terms.iter().enumerate() {
                    let (running, exit, seconds) = {
                        let log = term.log();
                        let running = log.running().is_some();
                        let (exit, seconds) = exit_seconds(log.last());
                        (running, exit, seconds)
                    };
                    let pid = term.pid();
                    let (host, far_cwd) = match term.place() {
                        crate::place::Place::Far(f) => {
                            let h = match &f.hop {
                                Some(hop) => format!("{}>{}", f.host, hop),
                                None => f.host.clone(),
                            };
                            (Some(h), f.path.clone())
                        }
                        _ => (None, None),
                    };
                    panes_json.push(serde_json::json!({
                        "id": pid,
                        "title": term.title(),
                        "cwd": term.cwd(),
                        "host": host,
                        "far_cwd": far_cwd,
                        "active": i == active_idx,
                        "own": own == Some(pid),
                        "running": running,
                        "exit": exit,
                        "seconds": seconds
                    }));
                }
                tabs_json.push(serde_json::json!({
                    "id": id,
                    "name": name_opt,
                    "title": title,
                    "active": active,
                    "panes": panes_json
                }));
            }
            let v = serde_json::json!({
                "window": std::process::id(),
                "level": level.name(),
                "active_tab": active_id,
                "tabs": tabs_json
            });
            done(state, name, false);
            answer.send(ctlproto::ok(v));
        }
        ctlproto::Cmd::Text { pane, last, lines } => {
            let (_, _, term) = match find_pane(state, pane, own) {
                Ok(x) => x,
                Err(r) => {
                    mark_refused();
                    answer.send(ctlproto::no(&r));
                    return;
                }
            };
            let id = term.pid();
            let control_text = state.borrow().cfg.control_text.clone();
            if !ctlproto::may_read(control_text == "all", own, id) {
                mark_refused();
                send_refusal(
                    &answer,
                    "refused",
                    "only the text of the own pane: Settings, Privacy, Text for scripts",
                );
                return;
            }
            let text = if last {
                match term.last_output() {
                    Some(t) => t,
                    None => {
                        mark_refused();
                        send_refusal(&answer, "notfound", "no output of a last command");
                        return;
                    }
                }
            } else {
                term.history_text(lines)
            };
            let red = session::redact_scrollback(&text);
            let trimmed = trim_trailing_blank_lines(&red);
            let v = serde_json::json!({"pane": id, "text": trimmed});
            done(state, name, true);
            answer.send(ctlproto::ok(v));
        }
        ctlproto::Cmd::Wait {
            pane,
            next,
            timeout_ms,
        } => {
            let (_, _, term) = match find_pane(state, pane, own) {
                Ok(x) => x,
                Err(r) => {
                    mark_refused();
                    answer.send(ctlproto::no(&r));
                    return;
                }
            };
            let pane_id = term.pid();
            let before = {
                let log = term.log();
                log.last().map(|r| r.n).unwrap_or(0)
            };
            if !next {
                let log = term.log();
                if log.running().is_none() && log.last().is_some() {
                    let (exit, seconds) = exit_seconds(log.last());
                    drop(log);
                    let v = serde_json::json!({
                        "pane": pane_id,
                        "exit": exit,
                        "seconds": seconds
                    });
                    done(state, name, false);
                    answer.send(ctlproto::ok(v));
                    return;
                }
            }
            let weak = Rc::downgrade(&term);
            let state_c = state.clone();
            let limit = if timeout_ms == 0 {
                Duration::ZERO
            } else {
                Duration::from_millis(timeout_ms)
            };
            later(limit, answer, move || {
                if let Err(r) = still(&state_c, ctlproto::Level::Look) {
                    return Some(Err(r));
                }
                let Some(term) = weak.upgrade() else {
                    return Some(Err(ctlproto::refuse("notfound", "the pane is closed")));
                };
                if !pane_alive(&state_c, &term) {
                    return Some(Err(ctlproto::refuse("notfound", "the pane is closed")));
                }
                let log = term.log();
                if log.running().is_some() {
                    return None;
                }
                let last = log.last();
                let n = last.map(|r| r.n).unwrap_or(0);
                if n == before {
                    return None;
                }
                drop(log);
                Some(Ok(outcome(&term, pane_id)))
            });
        }
        ctlproto::Cmd::NewTab { cwd, title, run } => {
            let cwd_ok = match &cwd {
                Some(c) if !crate::disk::is_dir(c) => {
                    mark_refused();
                    send_refusal(&answer, "notfound", format!("no folder {}", c));
                    return;
                }
                _ => cwd,
            };
            let tab_id = add_tab(state, cwd_ok.as_deref(), None);
            if let Some(t) = &title {
                set_tab_name(state, tab_id, t);
            }
            let panes = {
                let s = state.borrow();
                match find_tab_index(&s, tab_id) {
                    Some(i) => s.tabs[i].panes.clone(),
                    None => {
                        mark_refused();
                        send_refusal(&answer, "notfound", "the tab is gone");
                        return;
                    }
                }
            };
            touch();
            let term = panes.active();
            let state_c = state.clone();
            let run_c = run.clone();
            later(Duration::from_secs(10), answer, move || {
                if term.pid() <= 0 {
                    return None;
                }
                if let Some(line) = &run_c {
                    if ready(&state_c, &panes, &term).is_ok() {
                        if let Err(r) = still(&state_c, ctlproto::Level::Run) {
                            return Some(Err(r));
                        }
                        match place(&state_c, &term, line, true) {
                            Placed::Held => {
                                done(&state_c, "new-tab", true);
                                return Some(Err(ctlproto::refuse(
                                    "refused",
                                    "the command can lose data: it stands on the prompt and waits for your Enter",
                                )));
                            }
                            _ => {}
                        }
                        done(&state_c, "new-tab", true);
                        return Some(Ok(serde_json::json!({
                            "tab": tab_id,
                            "pane": term.pid()
                        })));
                    }
                    return None;
                }
                done(&state_c, "new-tab", true);
                Some(Ok(serde_json::json!({
                    "tab": tab_id,
                    "pane": term.pid()
                })))
            });
        }
        ctlproto::Cmd::Split {
            pane,
            down,
            cwd,
            run,
        } => {
            let (tab_id, panes, old) = match find_pane(state, pane, own) {
                Ok(x) => x,
                Err(r) => {
                    mark_refused();
                    answer.send(ctlproto::no(&r));
                    return;
                }
            };
            let cwd_ok = match &cwd {
                Some(c) if !crate::disk::is_dir(c) => {
                    mark_refused();
                    send_refusal(&answer, "notfound", format!("no folder {}", c));
                    return;
                }
                Some(c) => Some(c.clone()),
                None => old.base_dir(),
            };
            colourglue::next_like(&old);
            let term = make_term(state, cwd_ok.as_deref(), None);
            wire_term(state, &term);
            panes.set_active(&old);
            panes.split(!down, term.clone());
            touch();
            let state_c = state.clone();
            let run_c = run.clone();
            later(Duration::from_secs(10), answer, move || {
                if term.pid() <= 0 {
                    return None;
                }
                if let Some(line) = &run_c {
                    if ready(&state_c, &panes, &term).is_ok() {
                        if let Err(r) = still(&state_c, ctlproto::Level::Run) {
                            return Some(Err(r));
                        }
                        match place(&state_c, &term, line, true) {
                            Placed::Held => {
                                done(&state_c, "split", true);
                                return Some(Err(ctlproto::refuse(
                                    "refused",
                                    "the command can lose data: it stands on the prompt and waits for your Enter",
                                )));
                            }
                            _ => {}
                        }
                        done(&state_c, "split", true);
                        return Some(Ok(serde_json::json!({
                            "tab": tab_id,
                            "pane": term.pid()
                        })));
                    }
                    return None;
                }
                done(&state_c, "split", true);
                Some(Ok(serde_json::json!({
                    "tab": tab_id,
                    "pane": term.pid()
                })))
            });
        }
        ctlproto::Cmd::Focus { pane, tab } => {
            if let Some(tid) = tab {
                if !tab_exists(state, tid) {
                    mark_refused();
                    send_refusal(&answer, "notfound", format!("no tab {}", tid));
                    return;
                }
                switch_to_tab(state, tid);
                touch();
                done(state, name, true);
                answer.send(ctlproto::ok(serde_json::json!({"tab": tid})));
                return;
            }
            if let Some(pid) = pane {
                let (tab_id, panes, term) = match find_pane(state, Some(pid), own) {
                    Ok(x) => x,
                    Err(r) => {
                        mark_refused();
                        answer.send(ctlproto::no(&r));
                        return;
                    }
                };
                switch_to_tab(state, tab_id);
                panes.set_active(&term);
                panes.focus_active();
                touch();
                done(state, name, true);
                answer.send(ctlproto::ok(serde_json::json!({"tab": tab_id, "pane": pid})));
                return;
            }
            mark_refused();
            send_refusal(&answer, "usage", "focus needs a tab or a pane");
        }
        ctlproto::Cmd::Title { tab, text } => {
            let tab_id = if let Some(tid) = tab {
                if !tab_exists(state, tid) {
                    mark_refused();
                    send_refusal(&answer, "notfound", format!("no tab {}", tid));
                    return;
                }
                tid
            } else if let Some(own_id) = own {
                match find_pane_by_pid(state, own_id) {
                    Some((tid, _, _)) => tid,
                    None => {
                        mark_refused();
                        send_refusal(&answer, "notfound", "the own pane is gone");
                        return;
                    }
                }
            } else {
                let s = state.borrow();
                match active_tab(&s) {
                    Some(t) => t.id,
                    None => {
                        drop(s);
                        mark_refused();
                        send_refusal(&answer, "notfound", "no active tab");
                        return;
                    }
                }
            };
            set_tab_name(state, tab_id, &text);
            done(state, name, true);
            answer.send(ctlproto::ok(serde_json::json!({"tab": tab_id})));
        }
        ctlproto::Cmd::Theme { name: theme_name } => {
            if !themes::choices().iter().any(|c| *c == theme_name.as_str()) {
                mark_refused();
                send_refusal(&answer, "notfound", format!("no theme {}", theme_name));
                return;
            }
            apply_theme_by_name(state, &theme_name, false);
            done(state, name, true);
            answer.send(ctlproto::ok(serde_json::json!({"theme": theme_name})));
        }
        ctlproto::Cmd::Notice { text } => {
            toast(state, &format!("SCRIPT  \u{00b7}  {}", text), 5000);
            done(state, name, true);
            answer.send(ctlproto::ok(serde_json::json!({})));
        }
        ctlproto::Cmd::Put { pane, text } => {
            let (_, panes, term) = match find_pane(state, pane, own) {
                Ok(x) => x,
                Err(r) => {
                    mark_refused();
                    answer.send(ctlproto::no(&r));
                    return;
                }
            };
            let is_own = own == Some(term.pid());
            do_put(state, &panes, &term, &text, is_own, Some(answer));
        }
        ctlproto::Cmd::Run {
            pane,
            line,
            wait,
            timeout_ms,
        } => {
            let (_, panes, term) = match find_pane(state, pane, own) {
                Ok(x) => x,
                Err(r) => {
                    mark_refused();
                    answer.send(ctlproto::no(&r));
                    return;
                }
            };
            let is_own = own == Some(term.pid());
            do_run(state, &panes, &term, &line, wait, timeout_ms, is_own, answer);
        }
        ctlproto::Cmd::Open { text, base } => {
            do_open(state, &text, &base, level, answer);
        }
    }
}

pub(crate) fn start(state: &Rc<RefCell<State>>) {
    let overlay = state.borrow().overlay.clone();
    let label = gtk4::Label::new(None);
    label.add_css_class("vaanam-toast");
    label.set_halign(gtk4::Align::Center);
    label.set_valign(gtk4::Align::Start);
    label.set_margin_top(8);
    label.set_can_target(false);
    label.set_visible(false);
    overlay.add_overlay(&label);
    overlay.set_measure_overlay(&label, false);
    CTL.with(|c| {
        let mut c = c.borrow_mut();
        c.state = Rc::downgrade(state);
        c.sign = Some(label);
    });
    apply(state);
}

pub(crate) fn apply(state: &Rc<RefCell<State>>) {
    let level = {
        let s = state.borrow();
        ctlproto::Level::parse(&s.cfg.control)
    };
    let prev = CTL.with(|c| c.borrow().last_level);
    if level == ctlproto::Level::Off {
        let old = CTL.with(|c| c.borrow_mut().server.take());
        drop(old);
    } else {
        let need_open = CTL.with(|c| c.borrow().server.is_none());
        if need_open {
            let opened = ctlsock::Server::open(|asked| {
                glib::MainContext::default().invoke(move || {
                    let _ = crate::crash::guard("ctl", || on_ask(asked));
                });
            });
            match opened {
                Ok(server) => {
                    CTL.with(|c| c.borrow_mut().server = Some(server));
                }
                Err(e) => {
                    eprintln!("ctl: cannot open socket: {}", e);
                    toast(state, "CONTROL FROM SCRIPTS DOES NOT START", 5000);
                }
            }
        }
    }
    CTL.with(|c| c.borrow_mut().last_level = Some(level));
    if let Some(p) = prev {
        if level > p {
            if let Some(msg) = raise_text(level) {
                toast(state, msg, 5000);
            }
        }
    }
}

pub(crate) fn holds_enter(state: &Rc<RefCell<State>>) -> bool {
    let hit = CTL.with(|c| {
        let mut c = c.borrow_mut();
        match c.touched {
            Some(t) if t.elapsed() < Duration::from_millis(700) => {
                c.touched = None;
                true
            }
            _ => false,
        }
    });
    if hit {
        toast(
            state,
            "A SCRIPT CHANGED THIS JUST NOW  \u{00b7}  PRESS ENTER AGAIN",
            3000,
        );
    }
    hit
}

pub(crate) fn state_line() -> String {
    let (level, open, done, refused, last, sign_label) = CTL.with(|c| {
        let c = c.borrow();
        (
            c.last_level,
            c.server.is_some(),
            c.done,
            c.refused,
            c.last.clone(),
            c.sign.clone(),
        )
    });
    let sign = sign_label
        .map(|l| gtk4::prelude::WidgetExt::is_visible(&l))
        .unwrap_or(false);
    let level_s = level.map(|l| l.name()).unwrap_or("off");
    let last_s = if last.is_empty() { "-".to_string() } else { last };
    format!(
        "CTL level={} open={} done={} refused={} last={} sign={}",
        level_s, open, done, refused, last_s, sign
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_text_control() {
        assert_eq!(
            sign_text("new-tab"),
            "\u{25cf}  A SCRIPT CONTROLS THIS WINDOW  \u{00b7}  NEW TAB"
        );
    }

    #[test]
    fn sign_text_read() {
        assert_eq!(
            sign_text("text"),
            "\u{25cf}  A SCRIPT READS THIS WINDOW"
        );
    }

    #[test]
    fn raise_text_levels() {
        assert_eq!(raise_text(ctlproto::Level::Off), None);
        assert_eq!(raise_text(ctlproto::Level::Look), Some("SCRIPTS MAY NOW: LOOK"));
        assert_eq!(raise_text(ctlproto::Level::Write), Some("SCRIPTS MAY NOW: WRITE"));
        assert_eq!(
            raise_text(ctlproto::Level::Run),
            Some("SCRIPTS MAY NOW: RUN COMMANDS")
        );
    }

    #[test]
    fn trim_blank_lines() {
        assert_eq!(trim_trailing_blank_lines("a\nb\n\n"), "a\nb");
        assert_eq!(trim_trailing_blank_lines("a\n \n\t\n"), "a");
        assert_eq!(trim_trailing_blank_lines(""), "");
    }

    #[test]
    fn just_wrote_window() {
        assert!(!just_wrote(None, 42));
        assert!(just_wrote(Some((42, Duration::from_millis(0))), 42));
        assert!(just_wrote(Some((42, Duration::from_millis(1499))), 42));
        assert!(!just_wrote(Some((42, Duration::from_millis(1500))), 42));
        assert!(!just_wrote(Some((42, Duration::from_millis(10))), 43));
    }
}
