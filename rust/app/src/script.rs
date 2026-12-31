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
    if colourglue::script(state, step) {
        return false;
    }
    if outglue::step(state, step) || logglue::step(state, step) {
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
        } else if fb.is_open() && matches!(name, "Enter" | "Esc" | "Up" | "Down") {
            match name {
                "Enter" => {
                    fb.enter(false);
                }
                "Up" => fb.step(false),
                "Down" => fb.step(true),
                _ => fb.close(),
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
        } else if name == "CtrlL" {
            let s = state.borrow();
            if let Some(t) = active_tab(&*s) {
                t.panes.active().feed_text("\x0c");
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
    } else if paneglue::script(state, step) {
        // printed there
    } else if windowglue::script(state, step) {
        // printed there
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
    } else if step == "a11y?" {
        let win = state.borrow().window.clone();
        for line in crate::a11y::dump(&win) {
            println!("{}", line);
        }
    } else if step == "said?" {
        for text in crate::a11y::said() {
            println!("SAID {}", text);
        }
        println!("SAID END");
    } else if step == "area?" {
        println!("{}", areas::state_line(state));
    } else if let Some(name) = step.strip_prefix("area:key:") {
        if areas::test_key(state, name) {
            println!("AREAKEY {}", name);
        } else {
            println!("AREAKEY {} not used", name);
        }
    } else if step == "state" {
        print_state(state);
    } else if step == "live?" {
        println!("{}", crate::timers::line());
    } else if let Some(rest) = step.strip_prefix("size:") {
        let mut parts = rest.splitn(2, 'x');
        let ws = parts.next().unwrap_or("");
        let hs = parts.next().unwrap_or("");
        match (ws.parse::<i32>(), hs.parse::<i32>()) {
            (Ok(w), Ok(h)) if (200..=4000).contains(&w) && (200..=4000).contains(&h) => {
                let win = state.borrow().window.clone();
                win.set_default_size(w, h);
                println!("SIZE {}x{}", w, h);
            }
            _ => println!("SCRIPT bad step {}", step),
        }
    } else if let Some(n) = step.strip_prefix("tabtime:") {
        let count = n
            .parse::<usize>()
            .ok()
            .filter(|v| (1..=200).contains(v))
            .unwrap_or(20);
        crate::tabtime::run(state, count);
    } else if step == "place?" {
        println!("{}", remoteglue::place_line(state));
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
    } else if step == "prog?" {
        println!("{}", crate::proglue::debug_line(state));
    } else if step == "pics?" {
        let line = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active();
                    let layer = term.wire().layer();
                    match layer {
                        Some(l) => l.state_line(),
                        None => "PICS off".to_string(),
                    }
                }
                None => "PICS off".to_string(),
            }
        };
        println!("{}", line);
    } else if step == "clip?" {
        let clipboard = match gdk::Display::default() {
            Some(d) => d.clipboard(),
            None => {
                println!("CLIP -");
                return false;
            }
        };
        clipboard.read_text_async(gtk4::gio::Cancellable::NONE, move |res| {
            crate::crash::guard("clip", || match res {
                Ok(Some(text)) => {
                    let s = text.to_string();
                    let short: String = s.chars().take(2000).collect();
                    println!("CLIP {:?}", short);
                }
                _ => println!("CLIP -"),
            });
        });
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
    } else if step == "rows?" {
        let (term, recs) = {
            let s = state.borrow();
            match active_tab(&s) {
                Some(t) => {
                    let term = t.panes.active().clone();
                    let recs: Vec<cmdlog::Rec> = {
                        let lg = term.log();
                        let all = lg.recs();
                        let start = all.len().saturating_sub(8);
                        all[start..].to_vec()
                    };
                    (Some(term), recs)
                }
                None => (None, Vec::new()),
            }
        };
        let n = recs.len();
        let mut right = 0usize;
        if let Some(term) = term {
            for r in &recs {
                let row_s = r
                    .prompt_row
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".to_string());
                let end_s = r
                    .end_row
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".to_string());
                let exit_s = r
                    .exit
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".to_string());
                let text = match r.prompt_row {
                    Some(row) => term.row_text(row),
                    None => String::new(),
                };
                let first = r.line.lines().next().unwrap_or("").trim();
                let first24: String = r.line.chars().take(24).collect();
                let long_ok =
                    r.line.chars().count() > 24 && text.contains(&format!(" {}", first24));
                let ok = r.prompt_row.is_some()
                    && !first.is_empty()
                    && (text.ends_with(first) || long_ok);
                if ok {
                    right += 1;
                }
                let shown = text.replace('"', "'");
                println!(
                    "ROW n={} exit={} row={} end={} ok={} text=\"{}\"",
                    r.n, exit_s, row_s, end_s, ok, shown
                );
            }
        }
        println!("ROWS n={} right={}", n, right);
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
    } else if step == "findinfo?" {
        println!("{}", textglue::find_info(state));
    } else if step == "bulk?" {
        println!("{}", bulkglue::info());
    } else if step == "esc-bulk" {
        println!("ESC-BULK {}", bulkglue::esc(state));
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
    } else if step == "teach" {
        remoteglue::teach(state);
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
    } else if step == "calm?" {
        println!("{}", calm::state_line());
    } else if step == "desk:still" {
        calm::test_set("still");
    } else if step == "desk:contrast" {
        calm::test_set("contrast");
    } else if let Some(v) = step.strip_prefix("desk:scale=") {
        match v.parse::<f64>() {
            Ok(n) => calm::test_set(&format!("scale={}", n)),
            Err(_) => println!("SCRIPT bad step {}", step),
        }
    } else if step == "desk:none" {
        calm::test_set("none");
    } else if let Some(text) = step.strip_prefix("say:") {
        handle_spoken(state, text);
    } else if step == "voice?" {
        let (enabled, available, state_name, last, intent, pending, careful) = {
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
            let (pending, careful) = match &s.voice_pending {
                Some(p) => (p.line.clone(), p.careful),
                None => ("-".to_string(), false),
            };
            (enabled, available, state_name, last, intent, pending, careful)
        };
        println!(
            "VOICE enabled={} available={} state={} last={} intent={} pending={} careful={}",
            enabled, available, state_name, last, intent, pending, careful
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
    } else if step == "userkeys?" {
        println!("{}", userkeysglue::state_line());
    } else if let Some(text) = step.strip_prefix("hit:") {
        println!("HIT {} -> {}", text, userkeysglue::hit(state, text));
    } else if let Some(rest) = step.strip_prefix("settings:key:") {
        let mut parts = rest.splitn(2, '=');
        let id = parts.next().unwrap_or("");
        let key = parts.next().unwrap_or("");
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        sv.show_page("keys");
        userkeysglue::settings_ask(state, "@key:start", id);
        for part in key.split(' ') {
            userkeysglue::hit(state, part);
        }
        println!("SETKEY {} -> {}", id, userkeysglue::state_line());
    } else if step == "settings" {
        extras::toggle_settings(state);
    } else if step == "settings:end" {
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        sv.scroll_end();
    } else if let Some(name) = step.strip_prefix("settings:click:") {
        let sv = state.borrow().settings.clone();
        if !sv.is_open() {
            extras::toggle_settings(state);
        }
        let ok = sv.click_page(name);
        println!("SETCLICK {} ok={}", name, ok);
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
    } else if step == "settings:focus?" {
        let sv = state.borrow().settings.clone();
        println!("SETTINGSFOCUS name=\"{}\"", sv.focus_name());
    } else if let Some(name) = step.strip_prefix("settings:focus:") {
        let sv = state.borrow().settings.clone();
        let ok = sv.focus_on(name);
        println!("SETTINGSGOTO {} ok={}", name, ok);
    } else if step == "settings:press" {
        let sv = state.borrow().settings.clone();
        let ok = sv.press_focus();
        println!("SETTINGSPRESS ok={}", ok);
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
    } else if step == "ctl?" {
        println!("{}", ctlglue::state_line());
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
    } else if step == "copy?" {
        println!("{}", textglue::copy_line(state));
    } else if let Some(name) = step.strip_prefix("copy:") {
        textglue::copy_script(state, name);
    } else if let Some(letters) = step.strip_prefix("findopt:") {
        let fb = state.borrow().findbar.clone();
        let mut o = crate::findbar::FindOpts::default();
        if letters != "-" {
            for c in letters.chars() {
                match c {
                    'r' => o.regex = true,
                    'c' => o.case = true,
                    'w' => o.word = true,
                    'a' => o.all = true,
                    _ => {}
                }
            }
        }
        fb.set_opts(o);
    } else if let Some(text) = step.strip_prefix("feed:") {
        use vte4::prelude::TerminalExt as _;
        let payload = text.replace("\\n", "\r\n").replace("\\t", "\t");
        let s = state.borrow();
        if let Some(t) = active_tab(&s) {
            t.panes.active().widget().feed(payload.as_bytes());
        }
    } else if crate::profglue::step(state, step) {
        // printed there
    } else if crate::wsglue::step(state, step) {
        // printed there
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

enum Verdict {
    Go,
    Late,
    Wait,
}

fn verdict(hits: u32, needed: u32, passed_ms: u64, limit_ms: u64) -> Verdict {
    if hits >= needed {
        Verdict::Go
    } else if passed_ms >= limit_ms {
        Verdict::Late
    } else {
        Verdict::Wait
    }
}

/// One look at a wait step. None = not a wait step, Some(Ok) = there,
/// Some(Err(reason)) = not yet.
fn waiting(step: &str, state: &Rc<RefCell<State>>) -> Option<Result<(), String>> {
    if step == "ready" {
        let panes = {
            let s = state.borrow();
            active_tab(&s).map(|t| t.panes.clone())
        };
        let term = active_term(state);
        let (Some(panes), Some(term)) = (panes, term) else {
            return Some(Err("no active pane".to_string()));
        };
        return Some(match ctlglue::ready(state, &panes, &term) {
            Ok(()) => Ok(()),
            Err(reason) => Err(reason.to_string()),
        });
    }
    if let Some(text) = step.strip_prefix("until:") {
        let found = match active_term(state) {
            Some(term) => term.recent_text(60).contains(text),
            None => false,
        };
        return Some(if found {
            Ok(())
        } else {
            Err(text.to_string())
        });
    }
    None
}

fn print_wait(step: &str, ok: bool, ms: u64, reason: &str) {
    if step == "ready" {
        if ok {
            println!("READY ok ms={}", ms);
        } else {
            println!("READY late: {}", reason);
        }
    } else if let Some(text) = step.strip_prefix("until:") {
        if ok {
            println!("UNTIL ok {}", text);
        } else {
            println!("UNTIL late {}", text);
        }
    }
}

fn wait_for(
    step: String,
    state: Rc<RefCell<State>>,
    steps: Rc<Vec<String>>,
    idx: Rc<RefCell<usize>>,
    needed: u32,
) {
    let start = Instant::now();
    let mut hits: u32 = 0;
    let step_c = step.clone();
    let state_c = state.clone();
    let steps_c = steps.clone();
    let idx_c = idx.clone();
    crate::timers::timeout_add_local(Duration::from_millis(100), move || {
        let passed_ms = start.elapsed().as_millis() as u64;
        let mut reason = String::new();
        match waiting(&step_c, &state_c) {
            Some(Ok(())) => {
                hits += 1;
            }
            Some(Err(r)) => {
                hits = 0;
                reason = r;
            }
            None => {
                hits = 0;
            }
        }
        match verdict(hits, needed, passed_ms, 15000) {
            Verdict::Go => {
                print_wait(&step_c, true, passed_ms, &reason);
                schedule_script(steps_c.clone(), idx_c.clone(), state_c.clone(), 0);
                glib::ControlFlow::Break
            }
            Verdict::Late => {
                print_wait(&step_c, false, passed_ms, &reason);
                schedule_script(steps_c.clone(), idx_c.clone(), state_c.clone(), 0);
                glib::ControlFlow::Break
            }
            Verdict::Wait => glib::ControlFlow::Continue,
        }
    });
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
        } else if waiting(&step, &state).is_some() {
            let needed = if step == "ready" { 2 } else { 1 };
            wait_for(step.clone(), state.clone(), steps.clone(), idx.clone(), needed);
            return glib::ControlFlow::Break;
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
    use super::*;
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

    #[test]
    fn verdict_go_when_enough_hits() {
        assert!(matches!(verdict(2, 2, 0, 15000), Verdict::Go));
        assert!(matches!(verdict(3, 2, 0, 15000), Verdict::Go));
        assert!(matches!(verdict(1, 1, 0, 15000), Verdict::Go));
    }

    #[test]
    fn verdict_wait_when_time_left() {
        assert!(matches!(verdict(0, 2, 0, 15000), Verdict::Wait));
        assert!(matches!(verdict(1, 2, 14999, 15000), Verdict::Wait));
        assert!(matches!(verdict(0, 1, 0, 15000), Verdict::Wait));
    }

    #[test]
    fn verdict_late_when_time_over() {
        assert!(matches!(verdict(0, 2, 15000, 15000), Verdict::Late));
        assert!(matches!(verdict(1, 2, 15001, 15000), Verdict::Late));
        assert!(matches!(verdict(0, 1, 15000, 15000), Verdict::Late));
    }

    #[test]
    fn calm_defaults_are_auto() {
        let c = config::Config::default();
        assert_eq!(c.reduce_motion, "auto");
        assert_eq!(c.high_contrast, "auto");
    }

    #[test]
    fn calm_keys_parse_good_and_wrong() {
        let dir = std::env::temp_dir().join(format!("vaanam-calm-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let _ = std::fs::write(&path, r##"{"reduce_motion":"on","high_contrast":"off"}"##);
        let c = config::load_from(&dir);
        assert_eq!(c.reduce_motion, "on");
        assert_eq!(c.high_contrast, "off");
        let _ = std::fs::write(&path, r##"{"reduce_motion":"bogus","high_contrast":"nope"}"##);
        let c = config::load_from(&dir);
        assert_eq!(c.reduce_motion, "auto");
        assert_eq!(c.high_contrast, "auto");
        let _ = std::fs::remove_dir_all(&dir);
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
