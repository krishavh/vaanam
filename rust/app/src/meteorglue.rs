//! Big meteors: schedule, flare shake, shower toast. Part of the window.

use super::*;

fn data_dir() -> PathBuf {
    focus_data_dir()
}

fn marker_path() -> PathBuf {
    data_dir().join("meteor-day.txt")
}

fn today_key() -> String {
    match glib::DateTime::now_local() {
        Ok(dt) => format!("{}-{:02}-{:02}", dt.year(), dt.month(), dt.day_of_month()),
        Err(_) => String::new(),
    }
}

fn month_day() -> (u32, u32) {
    match glib::DateTime::now_local() {
        Ok(dt) => (dt.month() as u32, dt.day_of_month() as u32),
        Err(_) => (0, 0),
    }
}

fn rand01() -> f64 {
    (glib::random_int() as f64) / (i32::MAX as f64)
}

fn scripted(state: &Rc<RefCell<State>>) -> bool {
    let s = state.borrow();
    s.input_locked.get() && std::env::var("VAANAM_TEST_METEORS").ok().as_deref() != Some("1")
}

fn blocked(state: &Rc<RefCell<State>>) -> bool {
    let s = state.borrow();
    if !s.window.is_visible() {
        return true;
    }
    if s.window.is_suspended() {
        return true;
    }
    if s.focus.borrow().snapshot().state == "sprint" {
        return true;
    }
    if scripted(state) {
        return true;
    }
    if s.cfg.meteor_every <= 0.0 {
        return true;
    }
    if let Some(t) = s.focus_last_input.get().into() {
        let _ = t;
    }
    false
}

fn idle_too_long(state: &Rc<RefCell<State>>) -> bool {
    let s = state.borrow();
    let last = s.focus_last_input.get();
    last.elapsed().as_secs_f64() > 1200.0
}

fn shower_now() -> Option<&'static meteors::Shower> {
    let (m, d) = month_day();
    meteors::shower_on(m, d)
}

fn maybe_shower_toast(state: &Rc<RefCell<State>>) {
    let shower = match shower_now() {
        Some(s) => s,
        None => return,
    };
    let key = today_key();
    if key.is_empty() {
        return;
    }
    let path = marker_path();
    let already = std::fs::read_to_string(&path)
        .map(|s| s.trim() == key)
        .unwrap_or(false);
    if already {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, &key);
    let text = format!(
        "TONIGHT  \u{00b7}  {} METEOR SHOWER",
        shower.name.to_uppercase()
    );
    toast(state, &text, 4000);
}

fn schedule_next(state: &Rc<RefCell<State>>, delay_s: f64) {
    if !delay_s.is_finite() || delay_s <= 0.0 {
        return;
    }
    let ms = (delay_s * 1000.0) as u64;
    let st = state.clone();
    glib::timeout_add_local_once(Duration::from_millis(ms.max(40)), move || {
        fire_big(&st);
    });
}

fn fire_big(state: &Rc<RefCell<State>>) {
    // No fireball on light paper.
    let paper = crate::omarchy::look(state.borrow().theme).is_some_and(|l| l.paper);
    if paper || blocked(state) || idle_too_long(state) {
        schedule_next(state, 60.0);
        return;
    }
    let sky = state.borrow().sky.clone();
    if let Some(s) = &sky {
        s.fireball(1.0);
    }
    maybe_shower_toast(state);
    let shower = shower_now().is_some();
    let n = meteors::burst(rand01(), shower);
    for i in 0..n {
        let st = state.clone();
        let delay = 400 + (i as u64) * 1200;
        glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            if let Some(s) = st.borrow().sky.clone() {
                s.meteor(0.7);
            }
        });
    }
    let every = state.borrow().cfg.meteor_every;
    let gap = meteors::next_gap(every, rand01(), shower);
    schedule_next(state, gap);
}

pub fn start(state: &Rc<RefCell<State>>) {
    // On Omarchy a new window is an everyday thing, so none begins with a fireball.
    let first = if crate::omarchy::here() { state.borrow().cfg.meteor_every * 60.0 } else { 7.0 };
    schedule_next(state, first);
}

pub fn on_flare(state: &Rc<RefCell<State>>) {
    do_shake(state);
}

pub fn do_shake(state: &Rc<RefCell<State>>) {
    let (main_row, sky, shake_on) = {
        let s = state.borrow();
        (s.main_row.clone(), s.sky.clone(), s.cfg.meteor_shake)
    };
    if !shake_on {
        return;
    }
    let animations = gtk4::Settings::default()
        .map(|s| s.is_gtk_enable_animations())
        .unwrap_or(true);
    if !animations {
        return;
    }
    main_row.add_css_class("vaanam-shaking");
    if let Some(s) = &sky {
        s.shake();
    }
    let mr = main_row.clone();
    glib::timeout_add_local_once(Duration::from_millis(760), move || {
        mr.remove_css_class("vaanam-shaking");
    });
}

pub fn state_line(state: &Rc<RefCell<State>>) -> String {
    let s = state.borrow();
    let every = s.cfg.meteor_every;
    let shake = s.cfg.meteor_shake;
    let shower = shower_now().map(|sh| sh.name).unwrap_or("-");
    let next = if every <= 0.0 {
        "never".to_string()
    } else {
        format!("{:.0}", meteors::next_gap(every, 0.5, shower_now().is_some()))
    };
    format!(
        "METEORS every={} shake={} shower={} next={}",
        every, shake, shower, next
    )
}
