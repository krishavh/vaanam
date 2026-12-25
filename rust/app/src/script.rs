//! Script steps for tests and pictures (--script).
//! Part of the window: works on the `State` of main.rs.

use super::*;

pub(crate) fn take_shot(overlay: &Overlay, win: &ApplicationWindow, path: &std::path::Path) {
    let w = overlay.width().max(1) as f64;
    let h = overlay.height().max(1) as f64;
    let paintable = gtk4::WidgetPaintable::new(Some(overlay));
    let snapshot = gtk4::Snapshot::new();
    paintable.snapshot(&snapshot, w, h);
    let node = match snapshot.to_node() {
        Some(n) => n,
        None => {
            eprintln!("vaanam-rs: snapshot produced no node");
            return;
        }
    };
    let native = match win.native() {
        Some(n) => n,
        None => {
            eprintln!("vaanam-rs: window has no native surface");
            return;
        }
    };
    let renderer = match native.renderer() {
        Some(r) => r,
        None => {
            eprintln!("vaanam-rs: window has no renderer");
            return;
        }
    };
    let texture = renderer.render_texture(&node, None);
    match texture.save_to_png(path) {
        Ok(()) => println!("SHOT {}", path.display()),
        Err(e) => eprintln!("vaanam-rs: save png {}: {}", path.display(), e),
    }
}

// ------------------------------------------------------------------ script

pub(crate) fn print_state(state: &Rc<RefCell<State>>) {
    let s = state.borrow();
    let tabs = s.tabs.len();
    let active = s
        .tabs
        .iter()
        .position(|t| t.id == s.active_id)
        .map(|i| i + 1)
        .unwrap_or(0);
    let theme = s.theme.name;
    let titles: Vec<String> = s.tabs.iter().map(|t| t.title.clone()).collect();
    let titles_str = titles.join("|");
    let font_scale = s.font_scale;
    let strip_visible = s.strip.is_visible();
    let cwd = active_tab(&s)
        .and_then(|t| t.panes.active().cwd())
        .unwrap_or_default();
    let panes = active_tab(&s).map(|t| t.panes.len()).unwrap_or(0);
    let zen = s.zen.get();
    let mac_text_keys = s.cfg.mac_text_keys;
    println!(
        "STATE tabs={} active={} theme={} titles={} font_scale={:.2} strip_visible={} cwd={} panes={} zen={} mac_text_keys={}",
        tabs, active, theme, titles_str, font_scale, strip_visible, cwd, panes, zen, mac_text_keys
    );
}

pub(crate) fn run_script_step(
    step: &str,
    state: &Rc<RefCell<State>>,
) -> bool {
    let step = step.trim();
    if step.is_empty() {
        return false;
    }
    if step == "newtab" {
        action_new_tab(state);
    } else if step == "closetab" {
        action_close_tab(state);
    } else if step == "next" {
        action_next_tab(state);
    } else if step == "prev" {
        action_prev_tab(state);
    } else if let Some(n) = step.strip_prefix("goto:") {
        match n.parse::<usize>() {
            Ok(v) => action_goto_tab(state, v),
            Err(_) => println!("SCRIPT bad step {}", step),
        }
    } else if step == "sky" {
        action_next_sky(state);
    } else if let Some(name) = step.strip_prefix("sky:") {
        if name.is_empty() {
            println!("SCRIPT bad step {}", step);
        } else {
            set_theme_by_name(state, name);
        }
    } else if let Some(rest) = step.strip_prefix("moment:") {
        let sky = state.borrow().sky.clone();
        let sky = match sky {
            Some(s) => s,
            None => {
                println!("MOMENTS no sky");
                return false;
            }
        };
        if rest == "fireball" || rest.starts_with("fireball:") {
            let age = rest
                .strip_prefix("fireball:")
                .and_then(|v| v.parse::<f32>().ok());
            match age {
                Some(a) => sky.fireball_at(a, 1.0),
                None => sky.fireball(1.0),
            }
        } else if rest == "meteor" || rest.starts_with("meteor:") {
            let strength = rest
                .strip_prefix("meteor:")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            sky.meteor(strength);
        } else if rest == "ember" || rest.starts_with("ember:") {
            let strength = rest
                .strip_prefix("ember:")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            sky.ember(strength);
        } else if let Some(v) = rest.strip_prefix("moon:") {
            if v == "off" {
                sky.set_progress(None);
            } else {
                match v.parse::<f32>() {
                    Ok(n) => sky.set_progress(Some(n)),
                    Err(_) => println!("SCRIPT bad step {}", step),
                }
            }
        } else if rest == "freeze" {
            sky.freeze_moments(true);
            println!("MOMENTS frozen=true");
        } else if rest == "thaw" {
            sky.freeze_moments(false);
            println!("MOMENTS frozen=false");
        } else {
            println!("SCRIPT bad step {}", step);
        }
    } else if step == "moments?" {
        let sky = state.borrow().sky.clone();
        match sky {
            Some(s) => println!("MOMENTS {}", s.moments_line()),
            None => println!("MOMENTS no sky"),
        }
    } else if step == "meteors?" {
        println!("{}", meteorglue::state_line(state));
    } else if step == "veil?" {
        let sky = state.borrow().sky.clone();
        match sky {
            Some(s) => println!("VEIL {}", s.veil_line()),
            None => println!("VEIL no sky"),
        }
    } else if step == "zoom+" {
        action_zoom_in(state);
    } else if step == "zoom-" {
        action_zoom_out(state);
    } else if step == "zoom0" {
        action_zoom_reset(state);
    } else if let Some(text) = step.strip_prefix("type:") {
        let s = state.borrow();
        if let Some(t) = active_tab(&*s) {
            let term = t.panes.active();
            term.feed_text(&format!("{}\n", text));
            let cwd = term.cwd();
            s.focus.borrow_mut().note_command(text, cwd.as_deref());
        }
    } else if let Some(text) = step.strip_prefix("keys:") {
        let s = state.borrow();
        if let Some(t) = active_tab(&*s) {
            let term = t.panes.active();
            term.ghost().note_typed();
            term.feed_text(text);
        }
    } else if let Some(name) = step.strip_prefix("press:") {
        if name == "Esc" && voice_cancel_if_active(state) {
            return false;
        }
        let fb = state.borrow().findbar.clone();
        let ab = state.borrow().askbar.clone();
        let ov = state.borrow().keys_overlay.clone();
        let sp = state.borrow().sshpick.clone();
        if sp.is_open() && matches!(name, "Down" | "Up" | "Enter" | "Esc") {
            match name {
                "Down" => sp.move_selection(1),
                "Up" => sp.move_selection(-1),
                "Enter" => {
                    sp.activate_selected();
                }
                "Esc" => sp.close(),
                _ => {}
            }
        } else if fb.is_open() && (name == "Enter" || name == "Esc") {
            if name == "Enter" {
                fb.step(false);
            } else {
                fb.close();
            }
        } else if ab.is_open() && (name == "Enter" || name == "Esc") {
            if name == "Enter" {
                ab.press_enter();
            } else {
                ab.close();
            }
        } else if ov.is_open() && matches!(name, "Down" | "Up" | "Enter" | "Esc") {
            match name {
                "Down" => ov.move_selection(1),
                "Up" => ov.move_selection(-1),
                "Enter" => {
                    ov.activate_selected();
                }
                "Esc" => ov.close(),
                _ => {}
            }
        } else if name == "CtrlU" {
            let s = state.borrow();
            if let Some(t) = active_tab(&*s) {
                t.panes.active().feed_text("\x15");
            }
        } else if name == "Down" || name == "Up" {
            let s = state.borrow();
            if let Some(t) = active_tab(&*s) {
                let seq = if name == "Down" { "\x1b[B" } else { "\x1b[A" };
                t.panes.active().feed_text(seq);
            }
        } else {
            let typed_before = if name == "Enter" {
                let s = state.borrow();
                active_tab(&s).and_then(|t| t.panes.active().ghost().typed())
            } else {
                None
            };
            if name == "Enter" {
                let held = {
                    let s = state.borrow();
                    match active_tab(&s) {
                        Some(t) => {
                            let term = t.panes.active();
                            match &typed_before {
                                Some(line) if !line.is_empty() => term.check_risk(line),
                                _ => false,
                            }
                        }
                        None => false,
                    }
                };
                if held {
                    return false;
                }
            }
            let consumed = ghost_key(state, name);
            if name == "Enter" {
                let s = state.borrow();
                if let Some(t) = active_tab(&*s) {
                    let term = t.panes.active();
                    term.feed_text("\n");
                    if !consumed {
                        if let Some(line) = typed_before {
                            if !line.is_empty() {
                                let cwd = term.cwd();
                                s.focus.borrow_mut().note_command(&line, cwd.as_deref());
                            }
                        }
                    }
                }
            }
            let _ = consumed;
        }
    } else if let Some(combo) = step.strip_prefix("textkey:") {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut cmd = false;
        let mut key: Option<&str> = None;
        let mut bad = combo.is_empty();
        if !bad {
            let parts: Vec<&str> = combo.split('+').collect();
            for (i, p) in parts.iter().enumerate() {
                let last = i + 1 == parts.len();
                if last {
                    if p.is_empty() {
                        bad = true;
                    } else {
                        key = Some(p);
                    }
                } else {
                    match *p {
                        "ctrl" => ctrl = true,
                        "shift" => shift = true,
                        "alt" => alt = true,
                        "cmd" => cmd = true,
                        _ => bad = true,
                    }
                }
            }
        }
        let handled = match key {
            Some(k) if !bad => mac_text_key_action(state, k, ctrl, shift, alt, cmd),
            _ => false,
        };
        println!("TEXTKEY {} handled={}", combo, handled);
    } else if step == "risk?" {
        let (held, last) = {
            let s = state.borrow();
            let mut held = 0usize;
            let mut last = String::new();
            for t in s.tabs.iter() {
                for term in t.panes.terms() {
                    let (n, rule) = term.risk_debug();
                    held += n;
                    if !rule.is_empty() {
                        last = rule;
                    }
                }
            }
            (held, last)
        };
        let last_s = if last.is_empty() { "-".to_string() } else { last };
        println!("RISK held={} last={}", held, last_s);
    } else if step == "nl?" {
        let (shown, kind, cmd, source) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let vis = g.shows_plain_english();
                    let (kind, cmd, source) = g.nl_debug();
                    (vis, kind, cmd, source)
                }
                None => (false, "none".to_string(), String::new(), String::new()),
            }
        };
        let cmd_s = if cmd.is_empty() { "-".to_string() } else { cmd };
        let src_s = if source.is_empty() { "-".to_string() } else { source };
        println!(
            "NL shown={} kind={} cmd={} source={}",
            shown, kind, cmd_s, src_s
        );
    } else if step == "ghost" {
        let (visible, typed, suffix) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let vis = g.visible_suffix().is_some();
                    let typed = g.typed().unwrap_or_default();
                    let suffix = g.visible_suffix().unwrap_or_default();
                    (vis, typed, suffix)
                }
                None => (false, String::new(), String::new()),
            }
        };
        let typed_s = if typed.is_empty() { "-".to_string() } else { typed };
        let suffix_s = if suffix.is_empty() { "-".to_string() } else { suffix };
        let dbg = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().ghost().debug_line(),
                None => "why=no-prompt fg=- prompt=- keyed=false".to_string(),
            }
        };
        let vi = active_term(state).is_some_and(|t| t.ghost().is_vi());
        println!(
            "GHOST visible={} typed={} suffix={} {} vi={}",
            visible, typed_s, suffix_s, dbg, vi
        );
    } else if step == "panes?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            println!("{}", t.panes.dump());
        }
    } else if step == "topbar?" {
        let line = state.borrow().topbar.state_line();
        println!("{}", line);
    } else if step == "text?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let terms = t.panes.terms();
            for (i, term) in terms.iter().enumerate() {
                let text = term.recent_text(200);
                let last = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                println!("TEXT pane={} {}", i + 1, last);
            }
        }
    } else if step == "lines?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let terms = t.panes.terms();
            for (i, term) in terms.iter().enumerate() {
                let text = term.history_text(200);
                let lines: Vec<&str> = text
                    .lines()
                    .map(|l| l.trim_end())
                    .filter(|l| !l.trim().is_empty())
                    .collect();
                println!("LINES pane={} n={}", i + 1, lines.len());
                let start = lines.len().saturating_sub(12);
                for l in &lines[start..] {
                    println!("| {}", l);
                }
            }
        }
    } else if let Some(path) = step.strip_prefix("shot:") {
        let s = state.borrow();
        take_shot(&s.overlay, &s.window, std::path::Path::new(path));
    } else if step == "hud?" {
        let hud = { state.borrow().hud.clone() };
        println!("{}", hud.dump());
    } else if step == "focus?" {
        let (state_name, remaining, goal, step_i, step_n, sprints, hud_shown, bar_dump) = {
            let s = state.borrow();
            let sess = s.focus.borrow();
            let snap = sess.snapshot();
            let hud_shown = s.hud.is_shown();
            let bar_dump = s.focusbar.dump();
            (
                snap.state.clone(),
                snap.remaining_s,
                snap.goal.clone(),
                snap.step_index,
                snap.step_total,
                snap.sprints_today,
                hud_shown,
                bar_dump,
            )
        };
        println!(
            "FOCUS state={} remaining={} goal=\"{}\" step={}/{} sprints_today={} hud={} | {}",
            state_name, remaining, goal, step_i, step_n, sprints, hud_shown, bar_dump
        );
    } else if step == "state" {
        print_state(state);
    } else if step == "tabs?" {
        let line = state.borrow().strip_view.state_line();
        println!("{}", line);
    } else if let Some(rest) = step.strip_prefix("tabs:move:") {
        let mut parts = rest.splitn(2, ':');
        let a = parts.next().unwrap_or("");
        let b = parts.next().unwrap_or("");
        match (a.parse::<usize>(), b.parse::<usize>()) {
            (Ok(from), Ok(to)) => {
                let sv = state.borrow().strip_view.clone();
                let order = sv.order();
                if from < order.len() && to < order.len() && from != to {
                    let id = order[from];
                    let mut new_order = order.clone();
                    new_order.remove(from);
                    new_order.insert(to, id);
                    let mut s = state.borrow_mut();
                    let mut old: Vec<Tab> = std::mem::take(&mut s.tabs);
                    let mut new_tabs = Vec::with_capacity(old.len());
                    for id in &new_order {
                        if let Some(pos) = old.iter().position(|t| t.id == *id) {
                            new_tabs.push(old.remove(pos));
                        }
                    }
                    new_tabs.append(&mut old);
                    s.tabs = new_tabs;
                }
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if let Some(text) = step.strip_prefix("tabs:rename:") {
        let (sv, id) = {
            let s = state.borrow();
            (s.strip_view.clone(), s.active_id)
        };
        sv.set_name(id, Some(text));
        let mut s = state.borrow_mut();
        if let Some(t) = s.tabs.iter_mut().find(|t| t.id == id) {
            t.name = Some(text.to_string());
        }
    } else if step == "frame?" {
        let line = {
            let s = state.borrow();
            s.frame.state_line()
        };
        println!("{}", line);
    } else if step == "flow?" {
        println!("{}", flow::debug_line(state));
    } else if step == "bar" {
        views::toggle_bar(state);
    } else if let Some(rest) = step.strip_prefix("bar:key:") {
        let _ = views::bar_key(state, rest);
    } else if let Some(text) = step.strip_prefix("bar:") {
        views::bar_set_query(state, text);
    } else if step == "bar?" {
        println!("BAR {}", views::bar_state_line(state));
    } else if step == "kolam?" {
        println!("{}", kolamglue::debug_line(state));
    } else if step == "kolam:open" {
        kolamglue::toggle(state);
    } else if let Some(rest) = step.strip_prefix("kolam:key:") {
        let _ = kolamglue::key(state, rest);
    } else if step == "stars" {
        views::toggle(state);
    } else if step == "stars?" {
        println!("STARS {}", views::state_line(state));
    } else if let Some(rest) = step.strip_prefix("stars:key:") {
        let _ = views::send_key(state, rest);
    } else if let Some(text) = step.strip_prefix("stars:filter:") {
        views::set_filter(state, text);
    } else if let Some(dir_s) = step.strip_prefix("jump:") {
        let dir = match dir_s.parse::<i32>() {
            Ok(v) if v == -1 || v == 1 => v,
            _ => {
                println!("SCRIPT bad step {}", step);
                return false;
            }
        };
        let (ok, top) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let ok = term.jump_command(dir);
                    let top = crate::term::top_row(term.widget()).floor() as i64;
                    (ok, top)
                }
                None => (false, 0),
            }
        };
        println!("JUMP ok={} top={}", ok, top);
    } else if step == "badges?" {
        let line = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().badges_state_line(),
                None => "BADGES total=0 shown=0 [] mark=none".to_string(),
            }
        };
        println!("{}", line);
    } else if step == "lastout?" {
        let text = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().last_output(),
                None => None,
            }
        };
        match text {
            Some(t) => {
                let lines: Vec<&str> = t.lines().collect();
                println!("OUTPUT lines={}", lines.len());
                for l in lines.iter().take(3) {
                    println!("| {}", l);
                }
            }
            None => println!("OUTPUT lines=0"),
        }
    } else if step == "menu?" {
        let specs = appmenu::specs(&is_supported);
        let dump = appmenu::dump(&specs);
        println!("MENU {}", dump);
    } else if let Some(rest) = step.strip_prefix("drop:") {
        let paths: Vec<(String, bool)> = rest
            .split('|')
            .filter(|s| !s.is_empty())
            .map(|s| (s.to_string(), std::path::Path::new(s).is_dir()))
            .collect();
        let text = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let g = term.ghost();
                    let line = match g.typed() {
                        Some(v) if !v.is_empty() => Some(v),
                        _ => {
                            if g.prompt_text().is_some() {
                                Some(String::new())
                            } else {
                                None
                            }
                        }
                    };
                    dropin::text_for(&paths, line.as_deref())
                }
                None => String::new(),
            }
        };
        println!("DROP {}", text);
        if let Some(t) = active_term(state) {
            views::drop_paths(state, &t, &paths);
        }
    } else if let Some(rest) = step.strip_prefix("hover:") {
        let mut parts = rest.splitn(2, ',');
        let xs = parts.next().unwrap_or("");
        let ys = parts.next().unwrap_or("");
        match (xs.parse::<f64>(), ys.parse::<f64>()) {
            (Ok(x), Ok(y)) => {
                let path = views::hover_at(state, x, y);
                match path {
                    Some(p) => println!("HOVER {}", p),
                    None => println!("HOVER -"),
                }
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if let Some(text) = step.strip_prefix("paste:") {
        let text = text.replace("\\n", "\n");
        let res = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => t.panes.active().paste_check(&text),
                None => Err("no terminal".to_string()),
            }
        };
        match res {
            Ok(()) => println!("PASTE sent"),
            Err(msg) => println!("PASTE held: {}", msg),
        }
    } else if step == "peek" {
        bump_peek_gen(state);
        views::peek_action(state);
    } else if let Some(path) = step.strip_prefix("peek:") {
        bump_peek_gen(state);
        views::peek_path(state, path);
    } else if step == "peek?" {
        let line = {
            let s = state.borrow();
            s.peek_card.state_line()
        };
        println!("PEEK {}", line);
    } else if step == "recap?" {
        let line = {
            let s = state.borrow();
            s.recap_card.state_line()
        };
        println!("RECAP {}", line);
    } else if step == "daysky?" {
        let line = {
            let s = state.borrow();
            s.daysky.state_line()
        };
        println!("{}", line);
    } else if step == "offer?" {
        let s = state.borrow();
        let offer = active_tab(&s).and_then(|t| t.panes.active().ghost().offer());
        match offer {
            Some(o) => println!(
                "OFFER {} hint={} fix={}",
                o.command, o.hint, o.fix
            ),
            None => println!("OFFER -"),
        }
    } else if step == "cmds?" {
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            let term = t.panes.active();
            let lg = term.log();
            let active = lg.active();
            let n = lg.recs().len();
            let running = lg
                .running()
                .map(|r| r.line.clone())
                .unwrap_or_else(|| "-".to_string());
            let last_rec = lg.last();
            let last = last_rec
                .map(|r| r.line.clone())
                .unwrap_or_else(|| "-".to_string());
            let exit = last_rec
                .and_then(|r| r.exit)
                .map(|e| e.to_string())
                .unwrap_or_else(|| "-".to_string());
            let ms = last_rec.map(|r| r.ms).unwrap_or(-1);
            let rows = last_rec
                .and_then(|r| match (r.prompt_row, r.end_row) {
                    (Some(p), Some(e)) => Some(format!("{}..{}", p, e)),
                    _ => None,
                })
                .unwrap_or_else(|| "-".to_string());
            println!(
                "CMDS active={} n={} running={} last={} exit={} ms={} rows={}",
                active, n, running, last, exit, ms, rows
            );
            let recs = lg.recs();
            let start = recs.len().saturating_sub(5);
            for r in &recs[start..] {
                let row = r
                    .prompt_row
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".to_string());
                let ex = r
                    .exit
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "-".to_string());
                println!("| {} exit={} row={} {}", r.n, ex, row, r.line);
            }
        } else {
            println!("CMDS active=false n=0 running=- last=- exit=- ms=-1 rows=-");
        }
    } else if step == "keys?" {
        let s = state.borrow();
        let ov = s.keys_overlay.clone();
        let open = ov.is_open();
        let ids = ov.visible_ids();
        let first = ids.first().cloned().unwrap_or_default();
        let sel = ov.selected_id().unwrap_or_else(|| "-".to_string());
        let learned = ov.learned_count();
        println!(
            "KEYS open={} rows={} first={} sel={} learned={}",
            open, ids.len(), first, sel, learned
        );
    } else if step == "toast?" {
        let s = state.borrow();
        let shown = s.toast_label.is_visible();
        let text = s.toast_label.text().to_string();
        println!("TOAST shown={} text=\"{}\"", shown, text);
    } else if step == "shortcuts" {
        let (w, h, ov, learned) = {
            let s = state.borrow();
            let ov = s.keys_overlay.clone();
            let learned = s.coach.learned();
            (s.window.width(), s.window.height(), ov, learned)
        };
        if !ov.is_open() {
            ov.set_learned(&learned);
        }
        ov.toggle(w, h);
    } else if let Some(text) = step.strip_prefix("find:") {
        let fb = state.borrow().findbar.clone();
        fb.open(text);
        sync_findbar_margin(state);
    } else if step == "find?" {
        let fb = state.borrow().findbar.clone();
        println!("{}", fb.dump());
    } else if let Some(text) = step.strip_prefix("ask:") {
        let ab = state.borrow().askbar.clone();
        ab.open_ask();
        ab.submit(text);
    } else if step == "ask?" {
        let ab = state.borrow().askbar.clone();
        println!("{}", ab.dump());
    } else if step == "ssh" {
        action_ssh(state);
    } else if let Some(text) = step.strip_prefix("ssh:") {
        let sp = state.borrow().sshpick.clone();
        if !sp.is_open() {
            action_ssh(state);
        }
        sp.set_filter(text);
    } else if step == "ssh?" {
        let sp = state.borrow().sshpick.clone();
        println!("{}", sp.dump());
    } else if step == "explain" {
        action_explain(state);
    } else if let Some(text) = step.strip_prefix("filter:") {
        let ov = state.borrow().keys_overlay.clone();
        ov.set_filter(text);
    } else if let Some(id) = step.strip_prefix("act:") {
        run_action(state, id, None, coach::Via::Script);
    } else if let Some(rest) = step.strip_prefix("actvia:") {
        let mut parts = rest.splitn(2, ':');
        let how = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        let via = match how {
            "overlay" => Some(coach::Via::Overlay),
            "click" => Some(coach::Via::Click),
            "key" => Some(coach::Via::Key),
            "typed" => Some(coach::Via::Typed),
            "script" => Some(coach::Via::Script),
            _ => None,
        };
        match via {
            Some(v) if !id.is_empty() => {
                run_action(state, id, None, v);
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if step == "coach?" {
        let line = {
            let s = state.borrow();
            s.coach.dump()
        };
        println!("{}", line);
    } else if let Some(text) = step.strip_prefix("combo:") {
        let mac = keymap::is_mac();
        let result = match keymap::parse_combo(text) {
            Some(c) => {
                let mut shift = c.shift;
                if c.key == "+" || c.key == "-" {
                    shift = false;
                }
                let digit = if c.key.len() == 1 && c.key.as_bytes()[0].is_ascii_digit() {
                    c.key.parse::<usize>().ok()
                } else {
                    None
                };
                match keymap::action_for(c.ctrl, shift, c.alt, c.cmd, &c.key, mac, &is_supported) {
                    Some(id) => {
                        run_action(state, id, digit, coach::Via::Script);
                        Some(id)
                    }
                    None => None,
                }
            }
            None => None,
        };
        match result {
            Some(id) => println!("COMBO {} -> {}", text, id),
            None => println!("COMBO {} -> none", text),
        }
    } else if step == "reload" {
        reload_config(state);
    } else if step == "cfg?" {
        let s = state.borrow();
        let cfg = s.cfg.clone();
        let reloads = s.config_reloads.get();
        println!(
            "CFG font={} scale={:.2} scrollback={} cursor={} blink={} theme={} reloads={}",
            cfg.font,
            cfg.font_scale,
            cfg.scrollback,
            cfg.cursor_shape,
            cfg.cursor_blink,
            cfg.theme,
            reloads
        );
    } else if let Some(text) = step.strip_prefix("say:") {
        handle_spoken(state, text);
    } else if step == "voice?" {
        let (enabled, available, state_name, last, intent) = {
            let s = state.borrow();
            let enabled = s.cfg.voice.enabled;
            let (available, state_name) = match &s.voice {
                Some(v) => {
                    let v = v.borrow();
                    (v.available().is_ok(), v.state().to_string())
                }
                None => (false, "idle".to_string()),
            };
            let last = if s.voice_last.is_empty() {
                "-".to_string()
            } else {
                s.voice_last.clone()
            };
            let intent = if s.voice_last_intent.is_empty() {
                "-".to_string()
            } else {
                s.voice_last_intent.clone()
            };
            (enabled, available, state_name, last, intent)
        };
        println!(
            "VOICE enabled={} available={} state={} last={} intent={}",
            enabled, available, state_name, last, intent
        );
    } else if step == "session?" {
        let (restored, tabs, panes, save_ok, last_bytes) = {
            let s = state.borrow();
            let restored = s.session_restored.get();
            let tabs = s.tabs.len();
            let panes: Vec<String> = s
                .tabs
                .iter()
                .map(|t| t.panes.len().to_string())
                .collect();
            let save_ok = s.session_save_ok.get();
            let last_bytes = s.session_last_bytes.get();
            (restored, tabs, panes.join(","), save_ok, last_bytes)
        };
        println!(
            "SESSION restored={} tabs={} panes={} save_ok={} last_bytes={}",
            restored, tabs, panes, save_ok, last_bytes
        );
    } else if step == "settings" {
        extras::toggle_settings(state);
    } else if let Some(rest) = step.strip_prefix("settings:page:") {
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        let ok = sv.show_page(rest);
        println!("SETTINGS page={} ok={}", rest, ok);
    } else if let Some(text) = step.strip_prefix("settings:find:") {
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        sv.set_query(text);
    } else if let Some(rest) = step.strip_prefix("settings:set:") {
        let mut parts = rest.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        let json = parts.next().unwrap_or("");
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        match serde_json::from_str::<serde_json::Value>(json) {
            Ok(v) => {
                let ok = sv.set_value(key, v);
                println!("SETTINGS set={} ok={}", key, ok);
            }
            Err(e) => println!("SETTINGS bad json: {}", e),
        }
    } else if step == "settings?" {
        println!("SETTINGS {}", extras::settings_line(state));
    } else if step == "grab" {
        extras::grab_start(state);
    } else if let Some(rest) = step.strip_prefix("grab:letter:") {
        let ex = state.borrow().extras.clone();
        if !ex.grab.is_open() {
            extras::grab_start(state);
        }
        if let Some(c) = rest.chars().next() {
            let typed = ex.grab.letter(c.to_ascii_lowercase());
            match typed {
                grab::Typed::Done(i) => {
                    if let Some(hit) = ex.grab.hit(i) {
                        println!("GRAB hit={} kind={:?}", hit.text, hit.kind);
                    }
                    ex.grab.hide();
                }
                grab::Typed::Keep(_) => println!("GRAB keep"),
                grab::Typed::None => println!("GRAB none"),
            }
        }
    } else if step == "grab?" {
        println!("GRAB {}", extras::grab_line(state));
    } else if step == "complete" {
        extras::complete_open(state);
    } else if let Some(rest) = step.strip_prefix("pop:key:") {
        let ex = state.borrow().extras.clone();
        if ex.pop.is_open() {
            match rest {
                "Down" => ex.pop.step(1),
                "Up" => ex.pop.step(-1),
                "Page_Down" => ex.pop.step(8),
                "Page_Up" => ex.pop.step(-8),
                "Enter" => {
                    if let Some(c) = ex.pop.current() {
                        println!("POP take={}", c.text);
                    }
                    crate::extras::complete_key(
                        state,
                        gtk4::gdk::Key::Return,
                        false,
                        false,
                        false,
                        false,
                    );
                }
                "Esc" => {
                    crate::extras::complete_key(
                        state,
                        gtk4::gdk::Key::Escape,
                        false,
                        false,
                        false,
                        false,
                    );
                }
                _ => println!("SCRIPT bad step {}", step),
            }
        }
    } else if step == "pop?" {
        println!("POP {}", extras::pop_line(state));
    } else if step == "postcard" {
        extras::postcard(state);
    } else if step == "lens" {
        run_action(state, "lens", None, coach::Via::Script);
    } else if let Some(text) = step.strip_prefix("lens:find:") {
        let lv = state.borrow().lens.clone();
        lv.set_query(text);
    } else if let Some(n) = step.strip_prefix("lens:sort:") {
        match n.parse::<usize>() {
            Ok(v) => {
                let lv = state.borrow().lens.clone();
                lv.sort_by(v);
            }
            Err(_) => println!("SCRIPT bad step {}", step),
        }
    } else if step == "lens?" {
        let lv = state.borrow().lens.clone();
        println!("LENS {}", lv.state_line());
    } else if step == "eta?" {
        println!("{}", flow::eta_debug(state));
    } else if step == "sticky?" {
        println!("{}", extras::sticky_line(state));
    } else if step == "panic" {
        crate::timers::timeout_add_local_once(Duration::from_millis(1), || panic!("test of the net"));
    } else if step == "update?" {
        println!("{}", updateglue::state_line(state));
    } else if let Some(v) = step.strip_prefix("update:restart:") {
        updateglue::set(state, updateglue::Phase::Restart(v.to_string()));
    } else if step == "die" {
        // As the system does when memory runs out: no last word.
        // SAFETY: ends this process.
        unsafe {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
    } else if step == "save" {
        if state.borrow().session_save_ok.get() {
            save_session(state);
            println!("SAVE ok");
        } else {
            println!("SAVE off");
        }
    } else if step == "quit" {
        if state.borrow().session_save_ok.get() {
            save_session(state);
        }
        return true;
    } else {
        println!("SCRIPT bad step {}", step);
    }
    false
}

/// The end of a script is a normal end: the shells end too.
fn leave() -> ! {
    crate::anchor::bye();
    std::process::exit(0);
}

/// The pause after a step. VAANAM_SCRIPT_GAP=MS makes a stress test fast.
fn step_gap() -> u64 {
    std::env::var("VAANAM_SCRIPT_GAP").ok().and_then(|v| v.parse().ok()).unwrap_or(600)
}

pub(crate) fn schedule_script(
    steps: Rc<Vec<String>>,
    idx: Rc<RefCell<usize>>,
    state: Rc<RefCell<State>>,
    delay_ms: u64,
) {
    crate::timers::timeout_add_local(Duration::from_millis(delay_ms), move || {
        let i = *idx.borrow();
        if i >= steps.len() {
            leave();
        }
        let step = steps[i].clone();
        *idx.borrow_mut() = i + 1;

        let mut next_delay = step_gap();
        if let Some(ms_str) = step.strip_prefix("wait:") {
            match ms_str.parse::<u64>() {
                Ok(ms) => next_delay = ms,
                Err(_) => println!("SCRIPT bad step {}", step),
            }
        } else {
            let quit = run_script_step(&step, &state);
            if quit {
                leave();
            }
        }

        if *idx.borrow() >= steps.len() {
            leave();
        }
        schedule_script(steps.clone(), idx.clone(), state.clone(), next_delay);
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    fn contains_in_rs(dir: &Path, needle: &str) -> bool {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if contains_in_rs(&p, needle) {
                        return true;
                    }
                } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                    if let Ok(text) = std::fs::read_to_string(&p) {
                        if text.contains(needle) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    #[test]
    fn help_names_pop_key_down() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(
            contains_in_rs(&src, "pop:key:Down"),
            "script help text must name pop:key:Down"
        );
    }
}

pub(crate) fn run_script(
    script: &str,
    state: Rc<RefCell<State>>,
) {
    let steps: Vec<String> = script
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if steps.is_empty() {
        leave();
    }
    let steps = Rc::new(steps);
    let idx = Rc::new(RefCell::new(0usize));
    schedule_script(steps, idx, state, 600);
}
