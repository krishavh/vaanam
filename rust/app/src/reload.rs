//! Live reload of config.json.
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn config_text_ok(text: &str) -> bool {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) => v.is_object(),
        Err(_) => false,
    }
}

pub(crate) fn config_diff(old: &config::Config, new: &config::Config) -> Vec<&'static str> {
    let mut out = Vec::new();
    if old.theme != new.theme { out.push("theme"); }
    if old.font != new.font { out.push("font"); }
    if old.font_scale != new.font_scale { out.push("font_scale"); }
    if old.fps != new.fps { out.push("fps"); }
    if old.idle_fps != new.idle_fps { out.push("idle_fps"); }
    if old.calm_fps != new.calm_fps { out.push("calm_fps"); }
    if old.calm_after != new.calm_after { out.push("calm_after"); }
    if old.still_after != new.still_after { out.push("still_after"); }
    if old.render_scale != new.render_scale { out.push("render_scale"); }
    if old.sky_max_pixels != new.sky_max_pixels { out.push("sky_max_pixels"); }
    if old.dim != new.dim { out.push("dim"); }
    if old.opacity != new.opacity { out.push("opacity"); }
    if old.reactive != new.reactive { out.push("reactive"); }
    if old.hud != new.hud { out.push("hud"); }
    if old.confirm_close != new.confirm_close { out.push("confirm_close"); }
    if old.confirm_risky != new.confirm_risky { out.push("confirm_risky"); }
    if old.scrollback != new.scrollback { out.push("scrollback"); }
    if old.shell != new.shell { out.push("shell"); }
    if old.cursor_shape != new.cursor_shape { out.push("cursor_shape"); }
    if old.cursor_blink != new.cursor_blink { out.push("cursor_blink"); }
    if old.width != new.width { out.push("window.width"); }
    if old.height != new.height { out.push("window.height"); }
    if old.sky_time != new.sky_time { out.push("sky_time"); }
    if old.focus != new.focus { out.push("focus"); }
    if old.ai.enabled != new.ai.enabled { out.push("ai.enabled"); }
    if old.ai.base_url != new.ai.base_url { out.push("ai.base_url"); }
    if old.ai.model != new.ai.model { out.push("ai.model"); }
    if old.ai.api_key != new.ai.api_key { out.push("ai.api_key"); }
    if old.ssh_command != new.ssh_command { out.push("ssh.command"); }
    if old.restore_session != new.restore_session { out.push("restore_session"); }
    if old.restore_scrollback != new.restore_scrollback { out.push("restore_scrollback"); }
    if old.shell_integration != new.shell_integration { out.push("shell_integration"); }
    if old.mac_text_keys != new.mac_text_keys { out.push("mac_text_keys"); }
    if old.restore_lines != new.restore_lines { out.push("restore_lines"); }
    if old.coach != new.coach { out.push("coach"); }
    if old.kolam_day != new.kolam_day { out.push("kolam_day"); }
    if old.my_kolam != new.my_kolam { out.push("my_kolam"); }
    if old.sky_moments != new.sky_moments { out.push("sky_moments"); }
    if old.day_stars != new.day_stars { out.push("day_stars"); }
    if old.next_step != new.next_step { out.push("next_step"); }
    if old.fix_it != new.fix_it { out.push("fix_it"); }
    if old.one_bar != new.one_bar { out.push("one_bar"); }
    if old.badges != new.badges { out.push("badges"); }
    if old.paste_guard != new.paste_guard { out.push("paste_guard"); }
    if old.control != new.control { out.push("control"); }
    if old.control_text != new.control_text { out.push("control_text"); }
    if old.relay != new.relay { out.push("relay"); }
    if old.program_clipboard != new.program_clipboard { out.push("program_clipboard"); }
    if old.program_notes != new.program_notes { out.push("program_notes"); }
    if old.program_keys != new.program_keys { out.push("program_keys"); }
    if old.program_pictures != new.program_pictures { out.push("program_pictures"); }
    if old.program_titles != new.program_titles { out.push("program_titles"); }
    if old.peek != new.peek { out.push("peek"); }
    if old.recap != new.recap { out.push("recap"); }
    if old.sky_stars != new.sky_stars { out.push("sky_stars"); }
    if old.titlebar != new.titlebar { out.push("titlebar"); }
    if old.reading_light != new.reading_light { out.push("reading_light"); }
    if old.prompt != new.prompt { out.push("prompt"); }
    if old.meteor_every != new.meteor_every { out.push("meteor_every"); }
    if old.update_check != new.update_check { out.push("update_check"); }
    if old.sticky != new.sticky { out.push("sticky"); }
    if old.dim_panes != new.dim_panes { out.push("dim_panes"); }
    if old.pane_titles != new.pane_titles { out.push("pane_titles"); }
    if old.quick_key != new.quick_key { out.push("quick_key"); }
    if old.quick_hide != new.quick_hide { out.push("quick_hide"); }
    if old.quick_size != new.quick_size { out.push("quick_size"); }
    if old.cursor_trail != new.cursor_trail { out.push("cursor_trail"); }
    if old.expected_time != new.expected_time { out.push("expected_time"); }
    if old.kolam_turn != new.kolam_turn { out.push("kolam_turn"); }
    if old.top_row != new.top_row { out.push("top_row"); }
    if old.reduce_motion != new.reduce_motion { out.push("reduce_motion"); }
    if old.high_contrast != new.high_contrast { out.push("high_contrast"); }
    if old.keys != new.keys { out.push("keys"); }
    if old.key_set != new.key_set { out.push("key_set"); }
    if old.key_prefix != new.key_prefix { out.push("key_prefix"); }
    if old.tab_keeps_profile != new.tab_keeps_profile { out.push("tab_keeps_profile"); }
    if old.session_log != new.session_log { out.push("session_log"); }
    if old.session_log_mb != new.session_log_mb { out.push("session_log_mb"); }
    if old.session_log_days != new.session_log_days { out.push("session_log_days"); }
    if old.scrollback_command != new.scrollback_command { out.push("scrollback_command"); }
    if old.keep_shells != new.keep_shells { out.push("keep_shells"); }
    if old.voice != new.voice { out.push("voice"); }
    if old.text != new.text { out.push("colours"); }
    if old.profiles != new.profiles { out.push("profiles"); }
    if old.colour_rules != new.colour_rules { out.push("colour_rules"); }
    out
}

/// The calm settings changed: reload the style sheets, the text colours and the sky.
pub(crate) fn calm_changed(state: &Rc<RefCell<State>>) {
    crate::omarchy::again();
    crate::colourglue::repaint_all(state);
    let sky = state.borrow().sky.clone();
    if let Some(sky) = sky {
        sky.set_quiet(crate::calm::still());
    }
    let settings = state.borrow().settings.clone();
    settings.rebuild();
}

pub(crate) fn schedule_config_reload(state: &Rc<RefCell<State>>) {
    let src = state.borrow().config_reload_source.clone();
    if let Some(old) = src.take() {
        old.stop();
    }
    let st = state.clone();
    let src_c = src.clone();
    let id = crate::timers::timeout_add_local_once(Duration::from_millis(300), move || {
        src_c.set(None);
        reload_config(&st);
        crate::extras::settings_changed_on_disk(&st);
    });
    src.set(Some(id));
}

pub(crate) fn reload_config(state: &Rc<RefCell<State>>) {
    let path = config_dir_path().join("config.json");
    if path.is_file() {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                if !config_text_ok(&text) {
                    let already = state.borrow().config_invalid_toasted.get();
                    if !already {
                        state.borrow().config_invalid_toasted.set(true);
                        toast(state, "CONFIG NOT VALID \u{00b7} KEPT THE OLD ONE", 2500);
                    }
                    return;
                }
                state.borrow().config_invalid_toasted.set(false);
            }
            Err(e) => {
                eprintln!("vaanam-rs: read config: {}", e);
                return;
            }
        }
    } else {
        state.borrow().config_invalid_toasted.set(false);
    }
    let new = config::load();
    let old = state.borrow().cfg.clone();
    let changed = config_diff(&old, &new);
    if changed.is_empty() {
        return;
    }
    let new_rc = Rc::new(new);
    state.borrow_mut().cfg = new_rc.clone();
    if changed.contains(&"font_scale") {
        let scale = new_rc.font_scale.clamp(0.5, 3.0);
        state.borrow_mut().font_scale = scale;
    }
    let count = state.borrow().config_reloads.get() + 1;
    state.borrow().config_reloads.set(count);
    let terms = all_terms(state);
    for t in &terms {
        t.apply_config(&new_rc);
    }
    if changed.contains(&"keys")
        || changed.contains(&"key_set")
        || changed.contains(&"key_prefix")
        || changed.contains(&"profiles")
    {
        crate::userkeysglue::reload(state);
    }
    crate::colourglue::reload(state, &changed);
    if changed.contains(&"theme") {
        apply_theme_by_name(state, &new_rc.theme, false);
    }
    if changed.contains(&"hud") {
        let hud = state.borrow().hud.clone();
        hud.set_shown(new_rc.hud);
        sync_findbar_margin(state);
        sync_frame_room(state);
    }
    if changed.contains(&"top_row") {
        update_tab_strip(&mut state.borrow_mut());
    }
    if changed.contains(&"quick_key") {
        crate::quickglue::reload_key(state);
    }
    if changed.contains(&"reduce_motion") || changed.contains(&"high_contrast") {
        crate::calm::set_modes(&new_rc.reduce_motion, &new_rc.high_contrast);
        calm_changed(state);
    }
    if changed.contains(&"confirm_close") {
        state.borrow_mut().confirm_close = new_rc.confirm_close;
    }
    if changed.contains(&"kolam_day") || changed.contains(&"my_kolam") {
        crate::kolamglue::refresh(state);
    }
    if changed.contains(&"dim_panes") || changed.contains(&"pane_titles") {
        crate::paneglue::apply_look(state);
    }
    if changed.contains(&"sky_stars") {
        let ds = state.borrow().daysky.clone();
        ds.set_enabled(new_rc.sky_stars);
    }
    if let Some(sky) = state.borrow().sky.clone() {
        if changed.contains(&"fps") { sky.set_fps(new_rc.fps); }
        if changed.contains(&"calm_fps") { sky.set_calm_fps(new_rc.calm_fps); }
        if changed.contains(&"calm_after") { sky.set_calm_after(new_rc.calm_after); }
        if changed.contains(&"still_after") { sky.set_still_after(new_rc.still_after); }
        if changed.contains(&"dim") { sky.set_dim(new_rc.dim); }
        if changed.contains(&"reactive") { sky.set_reactive(new_rc.reactive); }
        if changed.contains(&"cursor_trail") { sky.set_trail(new_rc.cursor_trail); }
        if changed.contains(&"kolam_turn") { sky.set_turn(new_rc.kolam_turn as f32); }
    }
    let live = [
        "theme", "font", "font_scale", "scrollback", "cursor_shape", "cursor_blink",
        "hud", "fps", "calm_fps", "calm_after", "still_after", "dim", "reactive",
        "confirm_close", "restore_scrollback", "shell_integration", "restore_lines",
        "mac_text_keys", "kolam_day", "my_kolam", "sky_moments", "day_stars", "next_step", "fix_it",
        "one_bar", "badges", "paste_guard", "control", "control_text", "relay", "program_clipboard", "program_notes",
        "program_keys", "program_pictures", "program_titles", "peek", "recap", "sky_stars",
        "reading_light", "meteor_every", "update_check", "sticky",
        "dim_panes", "pane_titles",
        "quick_key", "quick_hide", "quick_size",
        "cursor_trail", "expected_time", "kolam_turn",
        "reduce_motion", "high_contrast",
        "keys", "key_set", "key_prefix",
        "tab_keeps_profile", "session_log", "session_log_mb", "session_log_days",
        "scrollback_command",
        "colours", "profiles", "colour_rules",
    ];
    let restart: Vec<&str> = changed
        .iter()
        .filter(|k| !live.contains(k))
        .cloned()
        .collect();
    let keys_changed = changed.contains(&"keys")
        || changed.contains(&"key_set")
        || changed.contains(&"key_prefix");
    if restart.is_empty() {
        if !(keys_changed && crate::userkeysglue::wrong_count() > 0) {
            toast(state, "CONFIG RELOADED", 2000);
        }
    } else {
        let keys = restart.join(", ");
        toast(
            state,
            &format!("CONFIG RELOADED \u{00b7} RESTART FOR: {}", keys),
            2500,
        );
    }
    if changed.contains(&"control") {
        ctlglue::apply(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;

    #[test]
    fn diff_reports_my_kolam() {
        let a = config::Config::default();
        let mut b = config::Config::default();
        b.my_kolam = "d3:1a90438c4".to_string();
        let d = config_diff(&a, &b);
        assert!(d.contains(&"my_kolam"));
    }
}
