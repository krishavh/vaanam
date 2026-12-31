//! The window on Omarchy: follows theme and font while it is open, and gives keys to the program in front.
//! Part of the window: works on the `State` of main.rs. The theme itself is in omarchy.rs.

use super::*;
use vte4::prelude::TerminalExt;

thread_local! {
    static WATCH: RefCell<Vec<gio::FileMonitor>> = const { RefCell::new(Vec::new()) };
}

/// Watch the theme and the font of Omarchy. Does nothing on another desktop.
pub(crate) fn start(state: &Rc<RefCell<State>>) {
    if !omarchy::here() {
        return;
    }
    omarchy::show(state.borrow().theme);
    let home = omarchy::home();
    if let Some(dir) = omarchy::current_dir(&home) {
        // `omarchy theme set` removes `theme` and renames the next one into its place: watch the folder around it.
        let st = state.clone();
        let look = vec![dir.join("theme"), dir.join("theme").join("colors.toml")];
        watch(
            gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE),
            look,
            move || {
                if omarchy::load() && st.borrow().cfg.theme == omarchy::SKY {
                    retheme(&st, themes::get(omarchy::SKY), false);
                }
            },
        );
    }
    let st = state.clone();
    let fonts_path = home.join(".config/fontconfig/fonts.conf");
    let fonts = gio::File::for_path(&fonts_path);
    watch(fonts.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE), vec![fonts_path], move || {
        let st = st.clone();
        glib::spawn_future_local(async move {
            if omarchy::read_font().await {
                reload_config(&st);
                // This program still has the fontconfig rules from before, and they turn every monospace font into
                // the old one. GTK reads the new rules a moment later, so the font is set again then.
                for ms in [1200, 1800] {
                    glib::timeout_future(Duration::from_millis(ms)).await;
                    let cfg = st.borrow().cfg.clone();
                    all_terms(&st).iter().for_each(|t| t.apply_config(&cfg));
                }
            }
        });
    });
}

fn watch(monitor: Result<gio::FileMonitor, glib::Error>, look_at: Vec<PathBuf>, changed: impl Fn() + 'static) {
    let changed = Rc::new(changed);
    match monitor {
        Ok(m) => {
            m.set_rate_limit(100);
            let c = changed.clone();
            m.connect_changed(move |_, _, _, _| {
                crate::crash::guard("theme", &*c);
            });
            WATCH.with_borrow_mut(|w| w.push(m));
        }
        Err(e) => eprintln!("vaanam-rs: cannot watch the Omarchy theme: {}", e),
    }
    let c = changed.clone();
    crate::filewatch::watch(look_at, move || {
        crate::crash::guard("theme", &*c);
    });
}

/// The window has the name that the shell or the program gives it, as the bar of Omarchy shows it.
pub(crate) fn name_window(state: &Rc<RefCell<State>>) {
    let Some(term) = active_term(state) else {
        return;
    };
    let name = term
        .widget()
        .window_title()
        .map(|t| crate::progtitle::clean(t.as_str()))
        .filter(|t| !t.is_empty())
        .map_or_else(|| term.title(), String::from);
    let win = state.borrow().window.clone();
    if win.title().as_deref() != Some(name.as_str()) {
        win.set_title(Some(&name));
    }
}

/// The card of the followed theme in the settings: a small kolam in its six colours.
pub(crate) fn picture(sky: &str, w: i32, h: i32) -> Option<gtk4::Widget> {
    let theme = omarchy::live().map(|l| &l.theme).filter(|t| t.name == sky)?;
    let area = gtk4::DrawingArea::new();
    area.set_content_width(w);
    area.set_content_height(h);
    area.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
        let colour = |i: usize| themes::hex_rgb(theme.palette[i]).map(f64::from);
        let [r, g, b] = colour(0);
        cr.set_source_rgb(r, g, b);
        let _ = cr.paint();
        cr.translate(w as f64 / 2.0, h as f64 / 2.0);
        let size = h as f64 * 0.42;
        cr.set_line_width(size * 0.055);
        let turn = std::f64::consts::TAU;
        for i in 0..24 {
            let [r, g, b] = colour([1, 3, 2, 6, 4, 5][i / 4]);
            cr.set_source_rgb(r, g, b);
            let a = turn * i as f64 / 24.0;
            cr.arc(size * 0.9 * a.cos(), size * 0.9 * a.sin(), size * 0.1, 0.0, turn);
            let _ = cr.stroke();
        }
        // The endless line of the knot in kolam.frag: 8 loops, 3 times around.
        let [r, g, b] = themes::hex_rgb(theme.accent).map(f64::from);
        cr.set_source_rgb(r, g, b);
        for i in 0..=240 {
            let a = turn * 3.0 * i as f64 / 240.0;
            let d = size * 0.72 * (0.60 + 0.355 * (a * 8.0 / 3.0).cos());
            cr.line_to(d * a.cos(), d * a.sin());
        }
        let _ = cr.stroke();
    });
});
    Some(area.upcast())
}

/// Keys that every terminal of Omarchy has: the clipboard on Insert, and Shift+Return as its own key, so that a
/// program can tell it from Return. True when the key was used.
pub(crate) fn key(state: &Rc<RefCell<State>>, key: gdk::Key, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> bool {
    if cmd || !omarchy::here() {
        return false;
    }
    let id = match (key, ctrl, shift, alt) {
        (gdk::Key::Insert | gdk::Key::KP_Insert, true, false, false) | (gdk::Key::Copy, ..) => "copy",
        (gdk::Key::Insert | gdk::Key::KP_Insert, false, true, false) | (gdk::Key::Paste, ..) => "paste",
        (gdk::Key::Return | gdk::Key::KP_Enter, false, true, _) => {
            let Some(term) = active_term(state).filter(|t| program_in(t)) else {
                return false;
            };
            term.feed_raw(if alt { b"\x1b[13;4u" } else { b"\x1b[13;2u" });
            return true;
        }
        _ => return false,
    };
    run_action(state, id, None, coach::Via::Key)
}

fn program_in(term: &Rc<Term>) -> bool {
    !running_in(std::slice::from_ref(term)).is_empty()
}

/// True for a key of Vaanam that has nothing to do here, so that tmux or an editor gets it: Alt+arrow with one
/// pane, Alt+digit and Ctrl+PageUp/PageDown with one tab, Ctrl+Space while a program runs.
pub(crate) fn for_the_program(state: &Rc<RefCell<State>>, key: gdk::Key, ctrl: bool, shift: bool, alt: bool, cmd: bool) -> bool {
    if cmd || crate::os::is_mac() {
        return false;
    }
    let (tabs, panes) = {
        let s = state.borrow();
        (s.tabs.len(), active_tab(&s).map_or(1, |t| t.panes.len()))
    };
    match key {
        gdk::Key::Left | gdk::Key::Right | gdk::Key::Up | gdk::Key::Down => alt && !ctrl && panes < 2,
        gdk::Key::Page_Up | gdk::Key::Page_Down => !shift && ctrl && !alt && tabs < 2,
        gdk::Key::space => !shift && ctrl && !alt && active_term(state).is_some_and(|t| program_in(&t)),
        k => {
            if shift {
                return false;
            }
            let ch = k.to_unicode();
            if alt && !ctrl && tabs < 2 && ch.is_some_and(|c| c.is_ascii_digit()) {
                return true;
            }
            ctrl && alt && panes < 2 && ch.is_some_and(|c| matches!(c, 'z' | 'x' | 'r' | 'e' | 'n'))
        }
    }
}
