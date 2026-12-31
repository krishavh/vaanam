//! The window side of the quick window.
//! Part of the window: uses the mail box of handoff.rs, the quick rules and the global key.

use super::*;

use std::cell::{Cell, RefCell};
use std::os::unix::process::CommandExt;
use std::process::Stdio;
use std::rc::Weak;

use crate::timers::Stop as _;

thread_local! {
    static SWITCH: RefCell<quick::Switch> = RefCell::new(quick::Switch::default());
    static BLUR: Cell<Option<glib::SourceId>> = Cell::new(None);
    static FRAMES: Cell<u64> = Cell::new(0);
    static SHOWS: Cell<u32> = Cell::new(0);
    static HIDES: Cell<u32> = Cell::new(0);
    static ASKED_AT: Cell<Option<i64>> = Cell::new(None);
    static SHOW_MS: Cell<f64> = Cell::new(0.0);
    static CLOCKED: Cell<bool> = Cell::new(false);
    static KEY_TIMER: Cell<Option<glib::SourceId>> = Cell::new(None);
    static KEY: RefCell<String> = RefCell::new(String::new());
}

static MAC_WARNED: std::sync::Once = std::sync::Once::new();

fn now_ms() -> u64 {
    (glib::monotonic_time() / 1000) as u64
}

fn stop_blur() {
    let id = BLUR.with(|c| c.take());
    if let Some(id) = id {
        id.stop();
    }
}

fn stop_key_timer() {
    let id = KEY_TIMER.with(|c| c.take());
    if let Some(id) = id {
        id.stop();
    }
}

fn key_timer_clear() {
    KEY_TIMER.with(|c| c.set(None));
}

/// The size of the first window: the quick size when this is the quick window.
pub(crate) fn first_size(cfg: &config::Config) -> (i32, i32, bool) {
    if !quick::is_quick() {
        return (cfg.width, cfg.height, false);
    }
    let mut monitors: Vec<(i32, i32)> = Vec::new();
    if let Some(display) = gtk4::gdk::Display::default() {
        let model = display.monitors();
        let n = gtk4::prelude::ListModelExt::n_items(&model);
        for i in 0..n {
            if let Some(item) = gtk4::prelude::ListModelExt::item(&model, i) {
                if let Ok(mon) = item.downcast::<gtk4::gdk::Monitor>() {
                    let geo = mon.geometry();
                    monitors.push((geo.width(), geo.height()));
                }
            }
        }
    }
    quick::size(&cfg.quick_size, &monitors, (cfg.width, cfg.height))
}

/// Start the quick window glue in this window.
pub(crate) fn start(state: &Rc<RefCell<State>>) {
    reload_key(state);
    if !quick::is_quick() {
        return;
    }
    let window = state.borrow().window.clone();
    let st = state.clone();
    window.connect_is_active_notify(move |_| {
        crate::crash::guard("quick active", || {
            active_changed(&st);
        });
    });
    let st2 = state.clone();
    window.connect_map(move |_| {
        crate::crash::guard("quick map", || {
            count_frames(&st2);
        });
    });
    if window.is_mapped() {
        count_frames(state);
    }
}

fn count_frames(state: &Rc<RefCell<State>>) {
    if CLOCKED.with(|c| c.get()) {
        return;
    }
    let window = state.borrow().window.clone();
    let Some(clock) = window.frame_clock() else {
        return;
    };
    CLOCKED.with(|c| c.set(true));
    clock.connect_after_paint(move |_| {
        crate::crash::guard("quick frame", || {
            FRAMES.with(|f| f.set(f.get().saturating_add(1)));
            let asked = ASKED_AT.with(|a| a.get());
            if let Some(t0) = asked {
                let now = glib::monotonic_time();
                let ms = (now - t0) as f64 / 1000.0;
                SHOW_MS.with(|m| m.set(ms));
                ASKED_AT.with(|a| a.set(None));
                if std::env::var("VAANAM_TRACE_QUICK").ok().as_deref() == Some("1") {
                    let mono_ms = glib::monotonic_time() / 1000;
                    println!("QUICK-FRAME ms={:.1} at={}", ms, mono_ms);
                }
            }
        });
    });
}

/// Answer a second call or a press of the global key.
pub(crate) fn asked(state: &Rc<RefCell<State>>, show_only: bool) {
    if !quick::is_quick() {
        return;
    }
    let window = state.borrow().window.clone();
    let visible = window.is_visible();
    let now = now_ms();
    let act = SWITCH.with(|s| s.borrow_mut().ask(now, show_only, visible));
    match act {
        quick::Act::Show => show(state),
        quick::Act::Hide => hide(state),
        quick::Act::Nothing => {}
    }
}

fn show(state: &Rc<RefCell<State>>) {
    stop_blur();
    ASKED_AT.with(|a| a.set(Some(glib::monotonic_time())));
    SHOWS.with(|s| s.set(s.get().saturating_add(1)));
    let (window, sky) = {
        let s = state.borrow();
        (s.window.clone(), s.sky.clone())
    };
    if let Some(sky) = sky {
        sky.set_away(false);
    }
    window.set_visible(true);
    window.present();
    let st = state.clone();
    crate::timers::idle_add_local_once(move || {
        focus_terminal_if_free(&st);
    });
}

fn hide(state: &Rc<RefCell<State>>) {
    stop_blur();
    HIDES.with(|h| h.set(h.get().saturating_add(1)));
    let (window, sky) = {
        let s = state.borrow();
        (s.window.clone(), s.sky.clone())
    };
    if let Some(sky) = sky {
        sky.set_away(true);
    }
    window.set_visible(false);
}

fn active_changed(state: &Rc<RefCell<State>>) {
    let (window, quick_hide) = {
        let s = state.borrow();
        (s.window.clone(), s.cfg.quick_hide)
    };
    if window.is_active() {
        stop_blur();
        return;
    }
    if !window.is_visible() || !quick_hide {
        return;
    }
    let already = BLUR.with(|c| {
        let cur = c.take();
        let set = cur.is_some();
        c.set(cur);
        set
    });
    if already {
        return;
    }
    blur_later(state, 200);
}

fn blur_later(state: &Rc<RefCell<State>>, ms: u64) {
    let st = state.clone();
    let id = crate::timers::timeout_add_local_once(Duration::from_millis(ms), move || {
        BLUR.with(|c| c.set(None));
        let (window, quick_hide) = {
            let s = st.borrow();
            (s.window.clone(), s.cfg.quick_hide)
        };
        if window.is_active() || !window.is_visible() || !quick_hide {
            return;
        }
        if busy(&st) {
            blur_later(&st, 500);
            return;
        }
        let now = now_ms();
        SWITCH.with(|s| s.borrow_mut().hidden_by_blur(now));
        hide(&st);
    });
    BLUR.with(|c| c.set(Some(id)));
}

fn busy(state: &Rc<RefCell<State>>) -> bool {
    if quickkey::asking() {
        return true;
    }
    let (settings, omni, askbar, sshpick, keys_overlay, focus_jot) = {
        let s = state.borrow();
        (
            s.settings.is_open(),
            s.omni.is_open(),
            s.askbar.is_open(),
            s.sshpick.is_open(),
            s.keys_overlay.is_open(),
            s.focus_jot_entry.clone(),
        )
    };
    if settings || omni || askbar || sshpick || keys_overlay {
        return true;
    }
    if gtk4::prelude::WidgetExt::is_visible(&focus_jot) {
        return true;
    }
    if windowglue::naming() {
        return true;
    }
    if colourglue::is_open() {
        return true;
    }
    if gtk4::Window::list_toplevels().len() > 1 {
        return true;
    }
    false
}

/// Read the wanted key and try to take it.
pub(crate) fn reload_key(state: &Rc<RefCell<State>>) {
    let trigger = {
        let s = state.borrow();
        quick::trigger(&s.cfg.quick_key)
    };
    let Some(trigger) = trigger else {
        stop_key_timer();
        quickkey::off();
        KEY.with(|k| k.borrow_mut().clear());
        return;
    };
    if crate::os::is_mac() {
        MAC_WARNED.call_once(|| {
            eprintln!(
                "vaanam-rs: quick_key works on Linux only; bind \"vaanam --quick\" in the Shortcuts app"
            );
        });
        return;
    }
    let same = KEY.with(|k| k.borrow().as_str() == trigger.as_str());
    if same {
        return;
    }
    KEY.with(|k| *k.borrow_mut() = trigger.clone());
    ask_for_key(state);
}

fn ask_for_key(state: &Rc<RefCell<State>>) {
    if quick::take_key() {
        let trigger = KEY.with(|k| k.borrow().clone());
        if !trigger.is_empty() {
            bind(state, &trigger);
        }
    } else {
        start_key_timer(state);
    }
}

fn start_key_timer(state: &Rc<RefCell<State>>) {
    stop_key_timer();
    let weak = Rc::downgrade(state);
    let id = crate::timers::timeout_add_local(Duration::from_secs(3), move || {
        let Some(st) = weak.upgrade() else {
            key_timer_clear();
            return glib::ControlFlow::Break;
        };
        let trigger = KEY.with(|k| k.borrow().clone());
        if trigger.is_empty() {
            key_timer_clear();
            return glib::ControlFlow::Break;
        }
        if quick::take_key() {
            key_timer_clear();
            bind(&st, &trigger);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    KEY_TIMER.with(|c| c.set(Some(id)));
}

fn bind(state: &Rc<RefCell<State>>, trigger: &str) {
    let no_path = quick::dir().join("key-no");
    if let Ok(text) = std::fs::read_to_string(&no_path) {
        if text.trim() == trigger {
            eprintln!("vaanam-rs: quick key refused: {}", trigger);
            quickkey::off();
            return;
        }
    }
    let weak = Rc::downgrade(state);
    let weak2 = weak.clone();
    let trig = trigger.to_string();
    quickkey::set(
        trigger,
        move || pressed(&weak),
        move |say| said(&weak2, &trig, say),
    );
}

fn said(weak: &Weak<RefCell<State>>, trigger: &str, say: &quickkey::Say) {
    match say {
        quickkey::Say::On(words) => {
            let _ = std::fs::remove_file(quick::dir().join("key-no"));
            let yes_path = quick::dir().join("key-yes");
            let already = std::fs::read_to_string(&yes_path)
                .map(|t| t.trim() == trigger)
                .unwrap_or(false);
            if !already {
                if let Some(st) = weak.upgrade() {
                    let text = on_text(words.as_str(), trigger);
                    toast(&st, &text, 2500);
                }
                let _ = std::fs::write(&yes_path, trigger);
            }
        }
        quickkey::Say::No(why) => {
            if why.as_str() == "the desktop closed it" {
                eprintln!("vaanam-rs: quick key: {}", why);
                return;
            }
            let _ = std::fs::write(quick::dir().join("key-no"), trigger);
            if let Some(st) = weak.upgrade() {
                let text = no_text(why.as_str());
                toast(&st, &text, 9000);
            }
            eprintln!("vaanam-rs: quick key: {}", why);
        }
    }
}

fn plain_words(words: &str) -> String {
    let mut rest = words.trim();
    if let Some(r) = rest.strip_prefix("Press ") {
        rest = r;
    }
    let mut out = String::new();
    loop {
        if let Some(r) = rest.strip_prefix("<Control>") {
            out.push_str("Ctrl+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Ctrl>") {
            out.push_str("Ctrl+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Primary>") {
            out.push_str("Ctrl+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Alt>") {
            out.push_str("Alt+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Shift>") {
            out.push_str("Shift+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Super>") {
            out.push_str("Super+");
            rest = r;
        } else if let Some(r) = rest.strip_prefix("<Meta>") {
            out.push_str("Super+");
            rest = r;
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

fn on_text(words: &str, trigger: &str) -> String {
    let shown = if words.is_empty() {
        trigger.to_uppercase()
    } else {
        plain_words(words).to_uppercase()
    };
    format!("QUICK WINDOW  \u{00b7}  {}", shown)
}

fn no_text(why: &str) -> String {
    format!(
        "NO KEY FOR THE QUICK WINDOW  \u{00b7}  {}  \u{00b7}  BIND  vaanam --quick  IN THE KEYBOARD SETTINGS OF YOUR DESKTOP",
        why.to_uppercase()
    )
}

fn pressed(weak: &Weak<RefCell<State>>) {
    if let Some(st) = weak.upgrade() {
        if quick::is_quick() {
            asked(&st, false);
            return;
        }
    }
    std::thread::spawn(move || {
        if let Some(pid) = quick::holder() {
            if handoff::ask_quick(pid, false) {
                return;
            }
        }
        let exe = match crate::os::exe() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("vaanam-rs: quick key: {}", e);
                return;
            }
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--quick")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: pre_exec runs between fork and exec in the child; setsid is
        // async-signal-safe and puts the quick window in its own session so it
        // does not end together with the window that started it.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        match cmd.spawn() {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(e) => {
                eprintln!("vaanam-rs: quick key: {}", e);
            }
        }
    });
}

/// A line about the quick window for tests.
pub(crate) fn state_line(state: &Rc<RefCell<State>>) -> String {
    let (window, sky_frames) = {
        let s = state.borrow();
        let sky_frames = s.sky.as_ref().map(|sky| sky.stats().frames).unwrap_or(0);
        (s.window.clone(), sky_frames)
    };
    let frames = FRAMES.with(|f| f.get());
    let shows = SHOWS.with(|s| s.get());
    let hides = HIDES.with(|h| h.get());
    let ms = SHOW_MS.with(|m| m.get());
    let w = window.default_width();
    let h = window.default_height();
    let max = window.is_maximized();
    format!(
        "QUICK mine={} visible={} active={} frames={} sky={} shows={} hides={} ms={:.1} size={}x{} max={}",
        quick::is_quick(),
        window.is_visible(),
        window.is_active(),
        frames,
        sky_frames,
        shows,
        hides,
        ms,
        w,
        h,
        max
    )
}

/// Script steps for tests.
pub(crate) fn script(state: &Rc<RefCell<State>>, step: &str) -> bool {
    match step {
        "quick?" => {
            println!("{}", state_line(state));
            true
        }
        "quick:ask" => {
            asked(state, false);
            true
        }
        "quick:show" => {
            asked(state, true);
            true
        }
        "quickkey?" => {
            println!("{}", quickkey::state_line());
            true
        }
        "quickkey:press" => {
            let weak = Rc::downgrade(state);
            pressed(&weak);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_strips_portal_text() {
        assert_eq!(plain_words("Press <Control><Alt>space"), "Ctrl+Alt+space");
        assert_eq!(plain_words("F12"), "F12");
        assert_eq!(plain_words("Press <Primary><Shift>t"), "Ctrl+Shift+t");
        assert_eq!(plain_words("<Super>k"), "Super+k");
    }

    #[test]
    fn on_text_uses_words_or_trigger() {
        assert_eq!(on_text("ready", "Ctrl+Alt+Q"), "QUICK WINDOW  \u{00b7}  READY");
        assert_eq!(on_text("", "Ctrl+Alt+Q"), "QUICK WINDOW  \u{00b7}  CTRL+ALT+Q");
        assert_eq!(
            on_text("Press <Control><Alt>space", "Ctrl+Alt+space"),
            "QUICK WINDOW  \u{00b7}  CTRL+ALT+SPACE"
        );
    }

    #[test]
    fn no_text_shows_reason_and_bind() {
        assert_eq!(
            no_text("the desktop closed it"),
            "NO KEY FOR THE QUICK WINDOW  \u{00b7}  THE DESKTOP CLOSED IT  \u{00b7}  BIND  vaanam --quick  IN THE KEYBOARD SETTINGS OF YOUR DESKTOP"
        );
    }
}
