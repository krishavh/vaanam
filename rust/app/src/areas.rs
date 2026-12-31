use super::*;
use gtk4::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Area {
    Terminal,
    Top,
    Panel,
    Other,
}

std::thread_local! {
    static THERE: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

pub(crate) fn there() -> bool {
    THERE.with(|c| c.get())
}

fn set_there(v: bool) {
    THERE.with(|c| c.set(v));
}

pub(crate) fn is_mine(id: &str) -> bool {
    matches!(id, "next-area" | "tab-left" | "tab-right")
}

fn after(now: Area, top: bool, panel: bool) -> Area {
    match now {
        Area::Terminal => {
            if top {
                Area::Top
            } else if panel {
                Area::Panel
            } else {
                Area::Terminal
            }
        }
        Area::Top => {
            if panel {
                Area::Panel
            } else {
                Area::Terminal
            }
        }
        Area::Panel => Area::Terminal,
        Area::Other => Area::Terminal,
    }
}

fn inside(w: &gtk4::Widget, area: &impl IsA<gtk4::Widget>) -> bool {
    let a: &gtk4::Widget = area.upcast_ref();
    w == a || w.is_ancestor(a)
}

pub(crate) fn area_of(state: &Rc<RefCell<State>>) -> Area {
    let (window, strip, hud) = {
        let s = state.borrow();
        (s.window.clone(), s.strip.clone(), s.hud.clone())
    };
    let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&window) else {
        return Area::Terminal;
    };
    if inside(&focus, &strip) {
        return Area::Top;
    }
    let hud_widget = hud.widget();
    if inside(&focus, &hud_widget) {
        return Area::Panel;
    }
    let stack = state.borrow().stack.clone();
    if inside(&focus, &stack) {
        return Area::Terminal;
    }
    Area::Other
}

fn focus_is_entry_in_strip(state: &Rc<RefCell<State>>) -> bool {
    let (window, strip) = {
        let s = state.borrow();
        (s.window.clone(), s.strip.clone())
    };
    let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&window) else {
        return false;
    };
    if !inside(&focus, &strip) {
        return false;
    }
    focus.is::<gtk4::Text>() || focus.is::<gtk4::Entry>()
}

fn focus_is_tab(state: &Rc<RefCell<State>>) -> bool {
    let window = state.borrow().window.clone();
    let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&window) else {
        return false;
    };
    focus.has_css_class("vaanam-tab")
}

fn focus_in_popover(state: &Rc<RefCell<State>>) -> bool {
    let window = state.borrow().window.clone();
    let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&window) else {
        return false;
    };
    focus.ancestor(gtk4::Popover::static_type()).is_some()
}

fn focus_in_entry(state: &Rc<RefCell<State>>) -> bool {
    let window = state.borrow().window.clone();
    let Some(focus) = gtk4::prelude::GtkWindowExt::focus(&window) else {
        return false;
    };
    focus.is::<gtk4::Text>()
}

fn move_focus_in_window(window: &gtk4::ApplicationWindow, widget: &gtk4::Widget, forward: bool) -> bool {
    let dir = if forward {
        gtk4::DirectionType::TabForward
    } else {
        gtk4::DirectionType::TabBackward
    };
    if widget.child_focus(dir) {
        return true;
    }
    gtk4::prelude::GtkWindowExt::set_focus(window, None::<&gtk4::Widget>);
    widget.child_focus(dir)
}

fn focus_area_widget(state: &Rc<RefCell<State>>, area: Area) -> Option<gtk4::Widget> {
    let s = state.borrow();
    match area {
        Area::Top => Some(s.strip.clone().upcast::<gtk4::Widget>()),
        Area::Panel => Some(s.hud.widget()),
        _ => None,
    }
}

fn say_area(window: &gtk4::ApplicationWindow, area: Area) {
    let text = match area {
        Area::Top => "Top row",
        Area::Panel => "Side panel",
        Area::Terminal => "Terminal",
        Area::Other => "Terminal",
    };
    crate::a11y::say(window, text, false);
}

fn say_tab_position(state: &Rc<RefCell<State>>, window: &gtk4::ApplicationWindow) {
    let (strip_view, active_id) = {
        let s = state.borrow();
        (s.strip_view.clone(), s.active_id)
    };
    let order = strip_view.order();
    let total = order.len();
    if let Some(pos) = order.iter().position(|&id| id == active_id) {
        let text = format!("Tab {} of {}", pos + 1, total);
        crate::a11y::say(window, &text, false);
    }
}

pub(crate) fn run(state: &Rc<RefCell<State>>, id: &str) -> bool {
    if !is_mine(id) {
        return false;
    }
    println!("ACTION {}", id);
    let window = state.borrow().window.clone();
    match id {
        "tab-left" | "tab-right" => {
            let (strip_view, active_id) = {
                let s = state.borrow();
                (s.strip_view.clone(), s.active_id)
            };
            let area = area_of(state);
            let was_tab = focus_is_tab(state);
            let by = if id == "tab-left" { -1 } else { 1 };
            if strip_view.shift(active_id, by) {
                if area == Area::Terminal {
                    set_there(false);
                    focus_focus_terminal(state);
                } else if was_tab {
                    strip_view.focus_tab(active_id);
                }
                say_tab_position(state, &window);
            }
            true
        }
        "next-area" => {
            if front_card(state).is_some() {
                return true;
            }
            let (strip, hud) = {
                let s = state.borrow();
                (s.strip.clone(), s.hud.clone())
            };
            let top = strip.is_mapped();
            let panel = hud.is_shown();
            let now = area_of(state);
            let next = after(now, top, panel);
            match next {
                Area::Top => {
                    set_there(true);
                    let strip_view = state.borrow().strip_view.clone();
                    let active_id = state.borrow().active_id;
                    strip_view.focus_tab(active_id);
                    window.set_focus_visible(true);
                    say_area(&window, Area::Top);
                }
                Area::Panel => {
                    set_there(true);
                    if let Some(w) = focus_area_widget(state, Area::Panel) {
                        if !w.grab_focus() {
                            w.child_focus(gtk4::DirectionType::TabForward);
                        }
                    }
                    window.set_focus_visible(true);
                    say_area(&window, Area::Panel);
                }
                Area::Terminal => {
                    set_there(false);
                    focus_focus_terminal(state);
                    window.set_focus_visible(true);
                    say_area(&window, Area::Terminal);
                }
                Area::Other => {
                    set_there(false);
                    focus_focus_terminal(state);
                    window.set_focus_visible(true);
                    say_area(&window, Area::Terminal);
                }
            }
            if !top && !panel {
                toast(state, "ONLY THE TERMINAL IS HERE", 2000);
            }
            true
        }
        _ => false,
    }
}

pub(crate) fn key(
    state: &Rc<RefCell<State>>,
    keyval: gdk::Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> Option<glib::Propagation> {
    let window = state.borrow().window.clone();
    let area = area_of(state);

    if keyval == gdk::Key::F6 && !ctrl && !shift && !alt && !cmd && area == Area::Terminal {
        let term = active_term(state);
        if let Some(term) = term {
            let running = running_in(&[term.clone()]);
            if !running.is_empty() {
                note_typed_active(state);
                return Some(glib::Propagation::Proceed);
            }
        }
    }

    if area != Area::Top && area != Area::Panel {
        return None;
    }

    if focus_is_entry_in_strip(state) {
        return Some(glib::Propagation::Proceed);
    }

    if keyval == gdk::Key::Escape && !ctrl && !shift && !alt && !cmd {
        set_there(false);
        focus_focus_terminal(state);
        return Some(glib::Propagation::Stop);
    }

    if keyval == gdk::Key::Tab || keyval == gdk::Key::ISO_Left_Tab {
        let forward = keyval == gdk::Key::Tab && !shift;
        if let Some(w) = focus_area_widget(state, area) {
            move_focus_in_window(&window, &w, forward);
            window.set_focus_visible(true);
            set_there(true);
        }
        return Some(glib::Propagation::Stop);
    }

    if area == Area::Top
        && !ctrl
        && !shift
        && !alt
        && !cmd
        && (keyval == gdk::Key::Left || keyval == gdk::Key::Right)
        && !focus_is_tab(state)
    {
        if let Some(w) = focus_area_widget(state, Area::Top) {
            let dir = if keyval == gdk::Key::Left {
                gtk4::DirectionType::Left
            } else {
                gtk4::DirectionType::Right
            };
            w.child_focus(dir);
            set_there(true);
        }
        return Some(glib::Propagation::Stop);
    }

    if ctrl
        && !shift
        && !alt
        && !cmd
        && (keyval == gdk::Key::Page_Up || keyval == gdk::Key::Page_Down)
    {
        return None;
    }

    if matches!(
        keyval,
        gdk::Key::Up
            | gdk::Key::Down
            | gdk::Key::Page_Up
            | gdk::Key::Page_Down
            | gdk::Key::Home
            | gdk::Key::End
            | gdk::Key::Return
            | gdk::Key::KP_Enter
            | gdk::Key::space
            | gdk::Key::Delete
            | gdk::Key::F2
    ) {
        return Some(glib::Propagation::Proceed);
    }

    if shift
        && !ctrl
        && !alt
        && !cmd
        && (keyval == gdk::Key::Left || keyval == gdk::Key::Right)
    {
        return Some(glib::Propagation::Proceed);
    }

    if ctrl
        && shift
        && !alt
        && !cmd
        && (keyval == gdk::Key::Left || keyval == gdk::Key::Right)
    {
        return Some(glib::Propagation::Proceed);
    }

    if !ctrl && !alt && !cmd {
        if let Some(ch) = keyval.to_unicode() {
            if !ch.is_control() {
                if let Some(term) = active_term(state) {
                    set_there(false);
                    focus_focus_terminal(state);
                    term.feed_text(&ch.to_string());
                    return Some(glib::Propagation::Stop);
                }
            }
        }
    }

    None
}

fn front_card(state: &Rc<RefCell<State>>) -> Option<(gtk4::Widget, &'static str)> {
    let s = state.borrow();
    if s.settings.is_open() {
        return Some((s.settings.widget().clone().upcast::<gtk4::Widget>(), "settings"));
    }
    if s.lens.is_open() {
        return Some((s.lens.widget().clone().upcast::<gtk4::Widget>(), "lens"));
    }
    if s.keys_overlay.is_open() {
        return Some((s.keys_overlay.widget().clone().upcast::<gtk4::Widget>(), "shortcuts"));
    }
    if s.findbar.is_open() {
        return Some((s.findbar.widget(), "findbar"));
    }
    if s.askbar.is_open() {
        return Some((s.askbar.widget(), "askbar"));
    }
    if s.sshpick.is_open() {
        return Some((s.sshpick.widget(), "sshpick"));
    }
    if s.omni.is_open() {
        return Some((s.omni.widget().clone().upcast::<gtk4::Widget>(), "omni"));
    }
    if let Some(w) = crate::colourglue::picker() {
        return Some((w, "picker"));
    }
    None
}

pub(crate) fn card_open(state: &Rc<RefCell<State>>) -> bool {
    front_card(state).is_some()
}

pub(crate) fn card_key(
    state: &Rc<RefCell<State>>,
    keyval: gdk::Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> Option<glib::Propagation> {
    let Some((card, name)) = front_card(state) else {
        return None;
    };
    if crate::userkeysglue::asking().is_some() {
        return None;
    }
    if focus_in_popover(state) {
        return Some(glib::Propagation::Proceed);
    }
    let window = state.borrow().window.clone();
    if (keyval == gdk::Key::Tab || keyval == gdk::Key::ISO_Left_Tab)
        && !ctrl
        && !alt
        && !cmd
    {
        let forward = keyval == gdk::Key::Tab && !shift;
        move_focus_in_window(&window, &card, forward);
        window.set_focus_visible(true);
        return Some(glib::Propagation::Stop);
    }
    if keyval == gdk::Key::Escape && !ctrl && !shift && !alt && !cmd {
        if focus_in_entry(state) {
            return None;
        }
        match name {
            "settings" => {
                let sv = state.borrow().settings.clone();
                sv.key("Esc");
            }
            "lens" => {
                let lv = state.borrow().lens.clone();
                lv.key("Esc");
            }
            "omni" => {
                let ov = state.borrow().omni.clone();
                ov.key("Esc");
            }
            "picker" => {
                crate::colourglue::picker_key("Esc");
            }
            "shortcuts" => {
                let ko = state.borrow().keys_overlay.clone();
                ko.close();
            }
            "findbar" => {
                let fb = state.borrow().findbar.clone();
                fb.close();
            }
            "askbar" => {
                let ab = state.borrow().askbar.clone();
                ab.close();
            }
            "sshpick" => {
                let sp = state.borrow().sshpick.clone();
                sp.close();
            }
            _ => {}
        }
        return Some(glib::Propagation::Stop);
    }
    None
}

pub(crate) fn start(state: &Rc<RefCell<State>>) {
    let provider = gtk4::CssProvider::new();
    crate::omarchy::style(
        &provider,
        ".vaanam-key-focus:focus-visible { outline: 2px solid #ffffff; outline-offset: -2px; border-radius: 9px; box-shadow: 0 0 0 1px rgba(0,0,0,0.75); }",
    );
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 3,
        );
    }
    crate::focusglue::watch_focus(state);
}

fn area_name(area: Area) -> &'static str {
    match area {
        Area::Terminal => "terminal",
        Area::Top => "top",
        Area::Panel => "panel",
        Area::Other => "other",
    }
}

fn focus_type_name(state: &Rc<RefCell<State>>) -> String {
    let window = state.borrow().window.clone();
    match gtk4::prelude::GtkWindowExt::focus(&window) {
        Some(w) => w.type_().name().to_string(),
        None => "none".to_string(),
    }
}

pub(crate) fn state_line(state: &Rc<RefCell<State>>) -> String {
    let area = area_of(state);
    let card = front_card(state).map(|(_, name)| name).unwrap_or("none");
    let focus = focus_type_name(state);
    format!("AREA {} card={} focus={}", area_name(area), card, focus)
}

pub(crate) fn test_key(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let (keyval, ctrl, shift, alt, cmd) = match name {
        "Tab" => (gdk::Key::Tab, false, false, false, false),
        "ShiftTab" => (gdk::Key::ISO_Left_Tab, false, true, false, false),
        "Esc" => (gdk::Key::Escape, false, false, false, false),
        "Left" => (gdk::Key::Left, false, false, false, false),
        "Right" => (gdk::Key::Right, false, false, false, false),
        "F6" => (gdk::Key::F6, false, false, false, false),
        _ => return false,
    };
    if card_key(state, keyval, ctrl, shift, alt, cmd).is_some() {
        return true;
    }
    key(state, keyval, ctrl, shift, alt, cmd).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_cycles_visible_areas() {
        assert_eq!(after(Area::Terminal, true, true), Area::Top);
        assert_eq!(after(Area::Top, true, true), Area::Panel);
        assert_eq!(after(Area::Panel, true, true), Area::Terminal);
        assert_eq!(after(Area::Terminal, false, true), Area::Panel);
        assert_eq!(after(Area::Panel, false, true), Area::Terminal);
        assert_eq!(after(Area::Terminal, true, false), Area::Top);
        assert_eq!(after(Area::Top, true, false), Area::Terminal);
        assert_eq!(after(Area::Terminal, false, false), Area::Terminal);
    }

    #[test]
    fn is_mine_matches_only_our_actions() {
        assert!(is_mine("next-area"));
        assert!(is_mine("tab-left"));
        assert!(is_mine("tab-right"));
        assert!(!is_mine("prev-tab"));
        assert!(!is_mine("rename-tab"));
    }
}
