//! Focus mode: the bar, the sprint keys and the calm look.
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn focus_cfg_f64(cfg: &config::Config, key: &str, default: f64) -> f64 {
    match cfg.focus.get(key) {
        Some(serde_json::Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(serde_json::Value::String(s)) => s.parse().unwrap_or(default),
        _ => default,
    }
}

pub(crate) fn focus_cfg_bool(cfg: &config::Config, key: &str, default: bool) -> bool {
    match cfg.focus.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(default),
        _ => default,
    }
}

pub(crate) fn focus_interval_ms(cfg: &config::Config) -> u64 {
    let scale = focus_cfg_f64(cfg, "focus.time_scale", 1.0);
    let scale = if scale.is_finite() && scale > 1.0 {
        scale
    } else {
        1.0
    };
    let ms = (1000.0 / scale).round() as u64;
    ms.max(20)
}

pub(crate) fn focus_update_bar(state: &Rc<RefCell<State>>) {
    let snap = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.snapshot()
    };
    let bar = state.borrow().focusbar.clone();
    bar.update(&snap);
    sync_focus_margin(state);
}

pub(crate) fn focus_focus_terminal(state: &Rc<RefCell<State>>) {
    let panes = {
        let s = state.borrow();
        active_tab(&s).map(|t| t.panes.clone())
    };
    if let Some(p) = panes {
        p.focus_active();
    }
}

/// Give the keyboard to the active terminal unless an entry or an open
/// overlay (bar, star map, key list, find bar, ask bar, ssh picker) owns it.
pub(crate) fn focus_terminal_if_free(state: &Rc<RefCell<State>>) {
    let (win, open) = {
        let s = state.borrow();
        let open = s.keys_overlay.is_open()
            || s.findbar.is_open()
            || s.askbar.is_open()
            || s.sshpick.is_open()
            || s.omni.is_open()
            || s.stars.view.is_open()
            || s.kolam.view.is_open();
        (s.window.clone(), open)
    };
    if open || crate::areas::card_open(state) {
        return;
    }
    if let Some(w) = gtk4::prelude::GtkWindowExt::focus(&win) {
        if w.is::<gtk4::Entry>() || w.is::<gtk4::TextView>() || w.is::<gtk4::Text>() {
            return;
        }
    }
    let area = crate::areas::area_of(state);
    if (area == crate::areas::Area::Top || area == crate::areas::Area::Panel)
        && crate::areas::there()
    {
        return;
    }
    focus_focus_terminal(state);
}

pub(crate) fn close_left_behind(state: &Rc<RefCell<State>>) -> bool {
    let mut closed = false;
    let omni = state.borrow().omni.clone();
    if omni.is_open() {
        omni.close();
        closed = true;
    }
    if crate::windowglue::naming() {
        crate::windowglue::leave_name(state);
        closed = true;
    }
    let entry = state.borrow().focus_jot_entry.clone();
    if gtk4::prelude::WidgetExt::is_visible(&entry) {
        entry.set_text("");
        entry.set_visible(false);
        closed = true;
    }
    closed
}

pub(crate) fn watch_focus(state: &Rc<RefCell<State>>) {
    let win = state.borrow().window.clone();
    let weak = Rc::downgrade(state);
    gtk4::prelude::GtkWindowExt::connect_focus_widget_notify(&win, move |_| {
        let weak = weak.clone();
        let _ = crate::crash::guard("focus-widget", move || {
            crate::timers::idle_add_local_once(move || {
                let st = match weak.upgrade() {
                    Some(s) => s,
                    None => return,
                };
                let win = st.borrow().window.clone();
                let focused = gtk4::prelude::GtkWindowExt::focus(&win);
                if let Some(w) = focused {
                    if w.is::<vte4::Terminal>() {
                        let _ = close_left_behind(&st);
                    }
                }
            });
        });
    });
}

pub(crate) fn focus_calm_on(state: &Rc<RefCell<State>>) {
    let cfg = state.borrow().cfg.clone();
    if !focus_cfg_bool(&cfg, "focus.calm", true) {
        return;
    }
    state.borrow().focus_calm.set(true);
    if !focus_cfg_bool(&cfg, "focus.hide_hud", true) {
        return;
    }
    let (hud, shown) = {
        let s = state.borrow();
        (s.hud.clone(), s.hud.is_shown())
    };
    if shown {
        hud.set_shown(false);
        state.borrow().focus_hud_hidden.set(true);
        sync_findbar_margin(state);
    }
}

/// Decide whether focus mode should restore the HUD when it ends.
/// `was_hidden_by_focus` is true when focus hid the HUD.
/// `hud_currently_shown` is the HUD's state right now.
/// The user's last choice wins: if the HUD is already shown, do nothing.
/// If focus hid it and it is still hidden, restore it.
pub(crate) fn focus_should_restore_hud(was_hidden_by_focus: bool, hud_currently_shown: bool) -> bool {
    was_hidden_by_focus && !hud_currently_shown
}

pub(crate) fn focus_calm_off(state: &Rc<RefCell<State>>) {
    state.borrow().focus_calm.set(false);
    let hidden = state.borrow().focus_hud_hidden.get();
    let (hud, shown) = {
        let s = state.borrow();
        (s.hud.clone(), s.hud.is_shown())
    };
    if focus_should_restore_hud(hidden, shown) {
        state.borrow().focus_hud_hidden.set(false);
        hud.set_shown(true);
        sync_findbar_margin(state);
    } else if hidden {
        state.borrow().focus_hud_hidden.set(false);
    }
}

pub(crate) fn focus_where_line(state: &Rc<RefCell<State>>) -> String {
    let info = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.where_was_i()
    };
    let mut parts: Vec<String> = Vec::new();
    let step = info.get("step").and_then(|v| v.as_str()).unwrap_or("");
    let goal = info.get("goal").and_then(|v| v.as_str()).unwrap_or("");
    if !step.is_empty() {
        parts.push(format!("You were on: {}.", step));
    } else if !goal.is_empty() {
        parts.push(format!("You were on: {}.", goal));
    }
    let cmd = info
        .get("last_command")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !cmd.is_empty() {
        let ago = info.get("ago_s").and_then(|v| v.as_i64()).unwrap_or(0);
        let mins = ago / 60;
        if mins < 1 {
            parts.push(format!("Last command: {} (just now).", cmd));
        } else {
            parts.push(format!("Last command: {} ({} min ago).", cmd, mins));
        }
    }
    if parts.is_empty() {
        "Nothing to go back to yet.".to_string()
    } else {
        parts.join(" ")
    }
}

pub(crate) fn focus_handle_event(state: &Rc<RefCell<State>>, ev: &focus::Event) {
    match ev.name.as_str() {
        "sprint-done" => {
            let bar = state.borrow().focusbar.clone();
            bar.celebrate();
        }
        "break-start" => {}
        "hyperfocus" => {
            let mins = ev.data.get("minutes").and_then(|v| v.as_i64()).unwrap_or(0);
            let text = format!(
                "{} minutes without a real break. Stand up now. The code will wait.",
                mins
            );
            let bar = state.borrow().focusbar.clone();
            bar.flash_text(&text, 4.0);
        }
        "welcome-back" => {
            let line = focus_where_line(state);
            if !line.is_empty() {
                let bar = state.borrow().focusbar.clone();
                bar.flash_text(&line, 4.0);
            }
        }
        _ => {}
    }
}

pub(crate) fn focus_ensure_tick(state: &Rc<RefCell<State>>) {
    if state.borrow().focus_tick.get() {
        return;
    }
    state.borrow().focus_tick.set(true);
    let st = state.clone();
    let cfg = state.borrow().cfg.clone();
    let interval = focus_interval_ms(&cfg);
    crate::timers::timeout_add_local(Duration::from_millis(interval), move || {
        let (events, snap, is_off) = {
            let s = st.borrow();
            let mut sess = s.focus.borrow_mut();
            let events = sess.tick();
            let snap = sess.snapshot();
            let is_off = sess.state() == "off";
            (events, snap, is_off)
        };
        for ev in &events {
            focus_handle_event(&st, ev);
        }
        {
            let bar = st.borrow().focusbar.clone();
            bar.update(&snap);
        }
        sync_focus_margin(&st);
        if is_off {
            st.borrow().focus_tick.set(false);
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

pub(crate) fn focus_action_start(state: &Rc<RefCell<State>>, minutes: f64) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    if minutes == 15.0 && state_name == "sprint" {
        let next = {
            let s = state.borrow();
            let mut sess = s.focus.borrow_mut();
            let _ = sess.check_next();
            sess.current_step().map(|(_, _, t)| t)
        };
        let text = next.unwrap_or_else(|| "step done".to_string());
        let bar = state.borrow().focusbar.clone();
        bar.flash_text(&text, 4.0);
        focus_update_bar(state);
        return;
    }
    if minutes == 15.0 && state_name == "break" {
        {
            let s = state.borrow();
            s.focus.borrow_mut().skip_break();
        }
        focus_update_bar(state);
        return;
    }
    {
        let s = state.borrow();
        s.focus.borrow_mut().start(None, Some(minutes));
    }
    focus_calm_on(state);
    focus_ensure_tick(state);
    focus_update_bar(state);
}

pub(crate) fn focus_action_break(state: &Rc<RefCell<State>>) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    match state_name.as_str() {
        "sprint" => {
            let s = state.borrow();
            s.focus.borrow_mut().take_break(None);
        }
        "break" => {
            let s = state.borrow();
            s.focus.borrow_mut().skip_break();
        }
        _ => {}
    }
    focus_update_bar(state);
}

pub(crate) fn focus_action_extend(state: &Rc<RefCell<State>>) {
    {
        let s = state.borrow();
        s.focus.borrow_mut().extend(5.0);
    }
    focus_update_bar(state);
}

pub(crate) fn focus_action_pause(state: &Rc<RefCell<State>>) {
    let state_name = {
        let s = state.borrow();
        let sess = s.focus.borrow();
        sess.state().to_string()
    };
    {
        let s = state.borrow();
        let mut sess = s.focus.borrow_mut();
        if state_name == "paused" {
            sess.resume();
        } else {
            sess.pause("user");
        }
    }
    focus_update_bar(state);
}

pub(crate) fn focus_action_stop(state: &Rc<RefCell<State>>) {
    {
        let s = state.borrow();
        s.focus.borrow_mut().stop();
    }
    focus_calm_off(state);
    focus_update_bar(state);
}

pub(crate) fn focus_jot_text(state: &Rc<RefCell<State>>, text: &str) {
    let path = {
        let s = state.borrow();
        let mut sess = s.focus.borrow_mut();
        sess.jot(text)
    };
    if !path.is_empty() {
        let bar = state.borrow().focusbar.clone();
        bar.flash_text("parked", 4.0);
    }
}

/// Decide whether the jot entry should be cleared when the prompt opens.
/// If the entry is already visible, keep the text the user typed.
pub(crate) fn focus_jot_should_clear(entry_visible: bool) -> bool {
    !entry_visible
}

/// Decide whether the jot entry needs its ancestors shown.
/// If the entry or its parent is hidden, we must show the bar.
pub(crate) fn focus_jot_needs_show(entry_visible: bool, parent_visible: bool) -> bool {
    !entry_visible || !parent_visible
}

pub(crate) fn focus_jot_prompt(state: &Rc<RefCell<State>>) {
    let entry = state.borrow().focus_jot_entry.clone();
    let entry_visible = gtk4::prelude::WidgetExt::is_visible(&entry);
    let parent_visible = gtk4::prelude::WidgetExt::parent(&entry)
        .map(|p| gtk4::prelude::WidgetExt::is_visible(&p))
        .unwrap_or(false);
    if focus_jot_should_clear(entry_visible) {
        entry.set_text("");
    }
    if focus_jot_needs_show(entry_visible, parent_visible) {
        entry.set_visible(true);
        let mut w = gtk4::prelude::WidgetExt::parent(&entry);
        while let Some(p) = w {
            if !gtk4::prelude::WidgetExt::is_visible(&p) {
                p.set_visible(true);
            }
            w = gtk4::prelude::WidgetExt::parent(&p);
        }
    }
    entry.grab_focus();
}

pub(crate) fn focus_note_input(state: &Rc<RefCell<State>>) {
    let now = Instant::now();
    let last = state.borrow().focus_last_input.get();
    if now.duration_since(last) < Duration::from_secs(1) {
        return;
    }
    state.borrow().focus_last_input.set(now);
    {
        let s = state.borrow();
        s.focus.borrow_mut().note_input();
    }
    focus_update_bar(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jot_clears_only_when_hidden() {
        assert!(focus_jot_should_clear(false));
        assert!(!focus_jot_should_clear(true));
    }

    #[test]
    fn jot_shows_when_entry_or_parent_hidden() {
        assert!(focus_jot_needs_show(false, true));
        assert!(focus_jot_needs_show(true, false));
        assert!(focus_jot_needs_show(false, false));
        assert!(!focus_jot_needs_show(true, true));
    }

    #[test]
    fn hud_restored_only_if_focus_hid_it_and_still_hidden() {
        assert!(focus_should_restore_hud(true, false));
        assert!(!focus_should_restore_hud(true, true));
        assert!(!focus_should_restore_hud(false, false));
        assert!(!focus_should_restore_hud(false, true));
    }
}
