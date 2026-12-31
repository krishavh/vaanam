//! Voice: the microphone key, the spoken sentence and what it does.
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn action_voice(state: &Rc<RefCell<State>>) {
    println!("ACTION voice");
    let voice = {
        let s = state.borrow();
        s.voice.clone()
    };
    let v = match voice {
        Some(v) => v,
        None => {
            toast(state, "VOICE IS OFF", 3000);
            return;
        }
    };
    let avail = v.borrow().available();
    if let Err(e) = avail {
        toast(state, &e, 6000);
        return;
    }
    let res = v.borrow_mut().toggle();
    if let Err(e) = res {
        toast(state, &e, 6000);
        return;
    }
    let is_idle = v.borrow().state() == "idle";
    if !is_idle {
        ensure_voice_timer(state);
    }
}

pub(crate) fn ensure_voice_timer(state: &Rc<RefCell<State>>) {
    if state.borrow().voice_timer.is_some() {
        return;
    }
    let st = state.clone();
    let id = crate::timers::timeout_add_local(Duration::from_millis(50), move || {
        let (events, is_idle) = {
            let s = st.borrow();
            let voice = match &s.voice {
                Some(v) => v.clone(),
                None => return glib::ControlFlow::Break,
            };
            let mut v = voice.borrow_mut();
            let events = v.poll();
            let is_idle = v.state() == "idle";
            (events, is_idle)
        };
        for ev in events {
            handle_voice_event(&st, ev);
        }
        if is_idle {
            st.borrow_mut().voice_timer = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    state.borrow_mut().voice_timer = Some(id);
}

pub(crate) fn voice_pill(state: &Rc<RefCell<State>>, text: &str) {
    let (label, src) = {
        let s = state.borrow();
        (s.toast_label.clone(), s.toast_source.clone())
    };
    if let Some(id) = src.take() {
        id.stop();
    }
    label.set_text(text);
    label.set_visible(true);
    state.borrow().voice_pill.set(true);
}

pub(crate) fn voice_pill_clear(state: &Rc<RefCell<State>>) {
    if !state.borrow().voice_pill.get() {
        return;
    }
    state.borrow().voice_pill.set(false);
    let label = state.borrow().toast_label.clone();
    label.set_visible(false);
}

pub(crate) fn voice_cancel_if_active(state: &Rc<RefCell<State>>) -> bool {
    let voice = {
        let s = state.borrow();
        s.voice.clone()
    };
    let v = match voice {
        Some(v) => v,
        None => return false,
    };
    let state_name = v.borrow().state().to_string();
    if state_name != "listening" && state_name != "thinking" {
        return false;
    }
    v.borrow_mut().cancel();
    true
}

pub(crate) fn level_bars(x: f32) -> &'static str {
    let v = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
    let n = (v * 8.0).round() as usize;
    let n = n.min(8);
    match n {
        0 => "",
        1 => "\u{2581}",
        2 => "\u{2581}\u{2582}",
        3 => "\u{2581}\u{2582}\u{2583}",
        4 => "\u{2581}\u{2582}\u{2583}\u{2584}",
        5 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}",
        6 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}",
        7 => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}",
        _ => "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}\u{2588}",
    }
}

pub(crate) fn handle_voice_event(state: &Rc<RefCell<State>>, ev: voice::VoiceEvent) {
    match ev {
        voice::VoiceEvent::State(s) => match s {
            "listening" => {
                let mac = crate::os::is_mac();
                let key = keymap::pretty(&keymap::first_key("voice", mac), mac);
                let text = format!(
                    "\u{25cf} LISTENING  \u{00b7}  {} TO STOP  \u{00b7}  ESC TO CANCEL",
                    key
                );
                voice_pill(state, &text);
            }
            "thinking" => {
                voice_pill(state, "\u{2026} THINKING");
            }
            "speaking" => {}
            "idle" => {
                voice_pill_clear(state);
            }
            _ => {}
        },
        voice::VoiceEvent::Level(x) => {
            let listening = {
                let s = state.borrow();
                match &s.voice {
                    Some(v) => v.borrow().state() == "listening",
                    None => false,
                }
            };
            if !listening {
                return;
            }
            let now = Instant::now();
            let last = state.borrow().voice_level_at.get();
            if now.duration_since(last) < Duration::from_millis(100) {
                return;
            }
            state.borrow().voice_level_at.set(now);
            let mac = crate::os::is_mac();
            let key = keymap::pretty(&keymap::first_key("voice", mac), mac);
            let bars = level_bars(x);
            let text = format!(
                "\u{25cf} LISTENING {}  \u{00b7}  {} TO STOP  \u{00b7}  ESC TO CANCEL",
                bars, key
            );
            voice_pill(state, &text);
        }
        voice::VoiceEvent::Error(text) => {
            toast(state, &text, 5000);
        }
        voice::VoiceEvent::Text(sentence) => {
            handle_spoken(state, &sentence);
        }
    }
}

pub(crate) fn valid_host(h: &str) -> bool {
    if h.is_empty() || h.len() > 253 {
        return false;
    }
    h.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

pub(crate) fn ssh_hosts() -> Vec<String> {
    let data_dir = focus_data_dir();
    let path = std::env::var("VAANAM_SSH_CONFIG")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let hosts = sshpick::load_hosts(path.as_deref());
    let recent = sshpick::recent_aliases(&data_dir);
    let sorted = sshpick::sorted_hosts(hosts, &recent);
    sorted.into_iter().map(|h| h.alias).collect()
}

fn now_ms() -> u64 {
    (glib::monotonic_time() / 1000).max(0) as u64
}

fn say_typed(state: &Rc<RefCell<State>>, line: &str, careful: bool) {
    let short: String = line.chars().take(60).collect();
    let text = if careful {
        format!("VOICE \u{00b7} {} \u{00b7} PRESS ENTER TO RUN", short)
    } else {
        format!("VOICE \u{00b7} {} \u{00b7} SAY \"RUN IT\" OR PRESS ENTER", short)
    };
    toast(state, &text, 6000);
}

pub(crate) fn type_into_terminal(state: &Rc<RefCell<State>>, text: &str) -> Option<bool> {
    let line = voiceplan::clean_line(text);
    if line.is_empty() {
        toast(state, "NOTHING TO TYPE", 2500);
        return None;
    }
    let term = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.active())
    };
    let term = match term {
        Some(t) => t,
        None => {
            toast(state, "NOTHING TO TYPE", 2500);
            return None;
        }
    };
    if !term.takes_a_line() {
        toast(
            state,
            "A PROGRAM IS RUNNING IN THIS PANE \u{b7} SAY \"NEW TAB\" FIRST",
            4000,
        );
        return None;
    }
    let cwd = term.cwd().unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let allow = decide::decide_run(&line, &cwd, &home, false).verdict == decide::Verdict::Allow;
    let careful = voiceplan::needs_key(&line, allow) || !term.at_local_shell();
    term.set_prompt_text(&line);
    let panes = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.clone())
    };
    if let Some(p) = panes {
        p.focus_active();
    }
    let now = now_ms();
    state.borrow_mut().voice_pending = Some(voiceplan::Pending {
        line,
        at_ms: now,
        careful,
    });
    Some(careful)
}

pub(crate) fn voice_answer(state: &Rc<RefCell<State>>, res: Result<String, String>) {
    let askbar = state.borrow().askbar.clone();
    match res {
        Err(e) => {
            if askbar.is_open() {
                askbar.set_error(&e);
            } else {
                toast(state, &e, 6000);
            }
            speak_answer(state, "I could not get an answer");
        }
        Ok(cmd) => {
            let trimmed = cmd.trim();
            if trimmed.is_empty() {
                if askbar.is_open() {
                    askbar.set_error("NO ANSWER");
                } else {
                    toast(state, "NO ANSWER", 3000);
                }
                return;
            }
            if cmd.starts_with('#') {
                if askbar.is_open() {
                    askbar.set_command(&cmd);
                } else {
                    let short: String = cmd.chars().take(60).collect();
                    toast(state, &short, 6000);
                }
                let spoken = voiceplan::spoken_answer(&cmd);
                speak_answer(state, &spoken);
                return;
            }
            let can_type = {
                let s = state.borrow();
                match active_tab(&s) {
                    Some(t) => t.panes.active().takes_a_line(),
                    None => true,
                }
            };
            if !can_type {
                if askbar.is_open() {
                    askbar.set_command(&cmd);
                }
                toast(
                    state,
                    "A PROGRAM IS RUNNING IN THIS PANE \u{b7} SAY \"NEW TAB\" FIRST",
                    4000,
                );
                return;
            }
            if askbar.is_open() {
                askbar.close();
            }
            if let Some(careful) = type_into_terminal(state, &cmd) {
                say_typed(state, &cmd, careful);
                if careful {
                    speak_answer(state, "This one needs the Enter key.");
                } else {
                    let spoken = voiceplan::spoken_answer(&cmd);
                    speak_answer(state, &spoken);
                }
            }
        }
    }
}

pub(crate) fn speak_answer(state: &Rc<RefCell<State>>, text: &str) {
    let (voice, speak) = {
        let s = state.borrow();
        (s.voice.clone(), s.cfg.voice.speak)
    };
    if !speak {
        return;
    }
    if let Some(v) = voice {
        v.borrow_mut().speak(text);
    }
}

pub(crate) fn handle_focus_intent(
    state: &Rc<RefCell<State>>,
    cmd: &str,
    minutes: Option<u32>,
    text: Option<&str>,
) {
    match cmd {
        "start" => {
            let m = minutes.map(|v| v as f64).unwrap_or(25.0);
            focus_action_start(state, m);
            toast(state, "VOICE \u{00b7} FOCUS START", 2500);
            speak_answer(state, "focus started");
        }
        "break" => {
            focus_action_break(state);
            toast(state, "VOICE \u{00b7} BREAK", 2500);
            speak_answer(state, "break");
        }
        "stop" => {
            focus_action_stop(state);
            toast(state, "VOICE \u{00b7} FOCUS STOP", 2500);
            speak_answer(state, "focus stopped");
        }
        "skip" => {
            focus_action_break(state);
            toast(state, "VOICE \u{00b7} SKIP BREAK", 2500);
            speak_answer(state, "back to work");
        }
        "where" => {
            let line = focus_where_line(state);
            toast(state, &line, 4000);
            speak_answer(state, "where you were");
        }
        "next" => {
            focus_action_start(state, 15.0);
            toast(state, "VOICE \u{00b7} NEXT STEP", 2500);
            speak_answer(state, "next step");
        }
        "jot" => {
            if let Some(t) = text {
                focus_jot_text(state, t);
                toast(state, "VOICE \u{00b7} PARKED", 2500);
                speak_answer(state, "parked");
            }
        }
        _ => {
            toast(state, &format!("NOT UNDERSTOOD \u{00b7} \"{}\"", cmd), 3000);
        }
    }
}

fn handle_wish(state: &Rc<RefCell<State>>, w: voiceplan::Wish, sentence: &str) {
    let term = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.active())
    };
    match w {
        voiceplan::Wish::TellWhenDone => {
            let running = term.as_ref().is_some_and(|t| t.log().running().is_some());
            if running {
                if let Some(t) = &term {
                    state.borrow().voice_tell.set(Some(t.pid()));
                }
                toast(state, "I TELL YOU WHEN IT IS DONE", 3000);
                speak_answer(state, "I will tell you");
            } else {
                toast(state, "NOTHING IS RUNNING HERE", 3000);
                speak_answer(state, "Nothing is running here");
            }
        }
        voiceplan::Wish::DontTell => {
            state.borrow().voice_tell.set(None);
            toast(state, "OK", 1500);
        }
        voiceplan::Wish::DidItWork => {
            let running = term.as_ref().and_then(|t| t.log().running().cloned());
            if let Some(r) = running {
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let secs = (now_secs - r.started).max(0) as u64;
                let text = if secs < 1 {
                    "Still running".to_string()
                } else {
                    format!("Still running, for {}", time_words_secs(secs))
                };
                toast(state, &text, 3000);
                speak_answer(state, &text);
            } else {
                let last = term.as_ref().and_then(|t| t.log().last().cloned());
                match last {
                    Some(r) => {
                        let secs = (r.ms.max(0) / 1000) as u64;
                        let text = voiceplan::done_words(&r.line, r.exit, secs);
                        toast(state, &text, 4000);
                        speak_answer(state, &text);
                    }
                    None => {
                        toast(state, "I HAVE NOT SEEN A COMMAND HERE YET", 3000);
                        speak_answer(state, "I have not seen a command here yet");
                    }
                }
            }
        }
        voiceplan::Wish::ReadThat => {
            let output = term
                .as_ref()
                .and_then(|t| t.last_output())
                .unwrap_or_default();
            let text = voiceplan::readable(&output);
            let short: String = text.chars().take(80).collect();
            toast(state, &short, 6000);
            speak_answer(state, &text);
        }
    }
    note_spoken(state, sentence, format!("{:?}", w));
}

fn time_words_secs(secs: u64) -> String {
    if secs < 60 {
        if secs == 1 {
            "1 second".to_string()
        } else {
            format!("{} seconds", secs)
        }
    } else if secs < 3600 {
        let m = secs / 60;
        if m == 1 {
            "1 minute".to_string()
        } else {
            format!("{} minutes", m)
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let hs = if h == 1 {
            "1 hour".to_string()
        } else {
            format!("{} hours", h)
        };
        if m == 0 {
            hs
        } else if m == 1 {
            format!("{} and 1 minute", hs)
        } else {
            format!("{} and {} minutes", hs, m)
        }
    }
}

pub(crate) fn voice_command_ended(
    state: &Rc<RefCell<State>>,
    pid: i32,
    line: &str,
    exit: Option<i32>,
    secs: u64,
) {
    if state.borrow().voice_tell.get() != Some(pid) {
        return;
    }
    state.borrow().voice_tell.set(None);
    let text = voiceplan::done_words(line, exit, secs);
    toast(state, &text, 5000);
    speak_answer(state, &text);
}

pub(crate) fn handle_fallback(state: &Rc<RefCell<State>>, sentence: &str) {
    let trimmed = sentence.trim();
    if trimmed.is_empty() {
        toast(state, "I HEARD NOTHING", 2500);
        return;
    }
    let router = nl::Router::new();
    if let Some(a) = router.resolve(trimmed) {
        if a.confident && !a.command.is_empty() {
            if let Some(careful) = type_into_terminal(state, &a.command) {
                say_typed(state, &a.command, careful);
            }
            return;
        }
    }
    let ai_on = {
        let s = state.borrow();
        s.ai_client.enabled()
    };
    if ai_on {
        state.borrow().voice_ask.set(true);
        let askbar = state.borrow().askbar.clone();
        askbar.open_ask();
        askbar.submit(trimmed);
        if state.borrow().voice_ask.get() {
            state.borrow().voice_ask.set(false);
            toast(state, "THE AI CARD IS BUSY", 3000);
        }
    } else {
        toast(
            state,
            &format!(
                "NOT UNDERSTOOD \u{00b7} \"{}\"  \u{00b7}  ASK \"WHAT CAN I SAY\"",
                trimmed
            ),
            3000,
        );
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SpokenPlan {
    RunAction(String),
    SetTheme(String),
    NextTheme,
    OpenSsh(String),
    TypeLine(String),
    Focus { cmd: String, minutes: Option<u32>, text: Option<String> },
    Fallback(String),
    Nothing,
}

pub(crate) fn spoken_plan(intent: &intents::Intent, known_action: bool) -> SpokenPlan {
    match intent {
        intents::Intent::None => SpokenPlan::Nothing,
        intents::Intent::Action(id) => {
            if known_action {
                SpokenPlan::RunAction(id.clone())
            } else {
                SpokenPlan::Fallback(id.clone())
            }
        }
        intents::Intent::Theme(name) => {
            if name == "next" {
                SpokenPlan::NextTheme
            } else {
                SpokenPlan::SetTheme(name.clone())
            }
        }
        intents::Intent::Ssh(host) => SpokenPlan::OpenSsh(host.clone()),
        intents::Intent::Ping(target) => {
            if target == "all" {
                SpokenPlan::Fallback("ping all".to_string())
            } else if valid_host(target) {
                SpokenPlan::TypeLine(format!("ping -c 4 {}", target))
            } else {
                SpokenPlan::Fallback(target.clone())
            }
        }
        intents::Intent::Focus { cmd, minutes, text } => match cmd.as_str() {
            "start" | "break" | "stop" | "skip" | "where" | "next" | "jot" => {
                SpokenPlan::Focus {
                    cmd: cmd.clone(),
                    minutes: *minutes,
                    text: text.clone(),
                }
            }
            _ => SpokenPlan::Fallback(cmd.clone()),
        },
        intents::Intent::Unknown(s) => SpokenPlan::Fallback(s.clone()),
    }
}

fn note_spoken(state: &Rc<RefCell<State>>, sentence: &str, intent: String) {
    let mut s = state.borrow_mut();
    s.voice_last = sentence.to_string();
    s.voice_last_intent = intent;
}

pub(crate) fn handle_spoken(state: &Rc<RefCell<State>>, sentence: &str) {
    let sentence = voiceplan::repair(sentence);
    if voiceplan::is_help(&sentence) {
        let lines = voiceplan::help_lines();
        let mut text = String::new();
        for (i, (said, what)) in lines.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&format!("\"{}\"  {}", said, what));
        }
        toast(state, &text, 12000);
        note_spoken(state, &sentence, "Help".to_string());
        return;
    }
    let p = state.borrow().voice_pending.clone();
    let term = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.active())
    };
    if let Some(term) = term {
        let on_prompt = term.typed_line();
        let follow = voiceplan::follow_up(p.as_ref(), on_prompt.as_deref(), &sentence, now_ms());
        match follow {
            voiceplan::FollowUp::Run => {
                let line = match &p {
                    Some(p) => p.line.clone(),
                    None => String::new(),
                };
                if !term.at_local_shell() {
                    toast(state, "THIS ONE NEEDS THE ENTER KEY", 3000);
                    speak_answer(state, "This one needs the Enter key.");
                    note_spoken(state, &sentence, format!("{:?}", follow));
                    return;
                }
                if term.check_risk(&line) {
                    note_spoken(state, &sentence, format!("{:?}", follow));
                    return;
                }
                term.feed_text("\r");
                toast(state, "VOICE \u{00b7} RUNS", 2500);
                speak_answer(state, "running");
                state.borrow_mut().voice_pending = None;
                note_spoken(state, &sentence, format!("{:?}", follow));
                return;
            }
            voiceplan::FollowUp::Clear => {
                term.feed_text("\x15");
                toast(state, "VOICE \u{00b7} CLEARED", 2500);
                state.borrow_mut().voice_pending = None;
                note_spoken(state, &sentence, format!("{:?}", follow));
                return;
            }
            voiceplan::FollowUp::NeedsKey => {
                toast(state, "THIS ONE NEEDS THE ENTER KEY", 3000);
                speak_answer(state, "This one needs the Enter key.");
                note_spoken(state, &sentence, format!("{:?}", follow));
                return;
            }
            voiceplan::FollowUp::Changed => {
                toast(state, "THE LINE HAS CHANGED \u{00b7} PRESS ENTER YOURSELF", 3000);
                state.borrow_mut().voice_pending = None;
                note_spoken(state, &sentence, format!("{:?}", follow));
                return;
            }
            voiceplan::FollowUp::NotAnAnswer => {
                state.borrow_mut().voice_pending = None;
            }
        }
    }
    if let Some(w) = voiceplan::wish(&sentence) {
        handle_wish(state, w, &sentence);
        return;
    }
    if let Some(line) = voiceplan::literal(&sentence) {
        if let Some(careful) = type_into_terminal(state, &line) {
            say_typed(state, &line, careful);
        }
        note_spoken(state, &sentence, "Literal".to_string());
        return;
    }
    let clusters: Vec<(String, Vec<String>)> = Vec::new();
    let hosts = ssh_hosts();
    let themes: Vec<String> = themes::choices().into_iter().map(str::to_string).collect();
    let intent = intents::parse(&sentence, &clusters, &hosts, &themes);
    note_spoken(state, &sentence, format!("{:?}", intent));
    let known = match &intent {
        intents::Intent::Action(id) => keymap::get(id).is_some(),
        _ => false,
    };
    let plan = spoken_plan(&intent, known);
    match plan {
        SpokenPlan::RunAction(id) => {
            run_action(state, &id, None, coach::Via::Typed);
            let label = keymap::get(&id).map(|sc| sc.label.clone()).unwrap_or_default();
            toast(state, &format!("VOICE \u{00b7} {}", label), 2500);
            speak_answer(state, &label);
        }
        SpokenPlan::SetTheme(name) => {
            set_theme_by_name(state, &name);
            toast(state, &format!("VOICE \u{00b7} {} SKY", name.to_uppercase()), 2500);
            speak_answer(state, &format!("{} sky", name));
        }
        SpokenPlan::NextTheme => {
            run_action(state, "next-sky", None, coach::Via::Typed);
            toast(state, "VOICE \u{00b7} NEXT SKY", 2500);
            speak_answer(state, "next sky");
        }
        SpokenPlan::OpenSsh(host) => {
            let sp = state.borrow().sshpick.clone();
            if !sp.is_open() {
                action_ssh(state);
            }
            sp.set_filter(&host);
            toast(state, &format!("VOICE \u{00b7} SSH {}", host), 2500);
            speak_answer(state, &format!("ssh {}", host));
        }
        SpokenPlan::TypeLine(line) => {
            if let Some(careful) = type_into_terminal(state, &line) {
                say_typed(state, &line, careful);
            }
        }
        SpokenPlan::Focus { cmd, minutes, text } => {
            handle_focus_intent(state, &cmd, minutes, text.as_deref());
        }
        SpokenPlan::Fallback(s) => {
            if s == "ping all" {
                toast(state, "PING ALL NEEDS CLUSTERS \u{00b7} NOT IN THIS BUILD", 3000);
            } else {
                handle_fallback(state, &s);
            }
        }
        SpokenPlan::Nothing => {
            toast(state, "I HEARD NOTHING", 2500);
        }
    }
}
