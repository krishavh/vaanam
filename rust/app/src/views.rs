//! Star map wiring: day selection, pick actions, test data.
//! Child of the crate root; uses private items of main.rs through `crate::`.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;

use crate::cmdlog::{self, Star};
use crate::dropin;
use crate::starview::{Item, StarView};
use crate::{active_term, toast, State, Term};
use crate::peek;
use crate::recap;
use vte4::prelude::*;

const RECAP_CSS: &str = r#"
.vaanam-recap-title {
    font-size: 10px;
    letter-spacing: 2px;
    font-weight: 600;
}
.vaanam-recap-line {
    font-size: 12px;
    color: rgba(232, 236, 244, 0.85);
}
.vaanam-recap-hint {
    font-size: 11px;
    color: rgba(232, 236, 244, 0.5);
}
"#;

thread_local! {
    static RECAP_CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

fn load_recap_css() {
    RECAP_CSS_LOADED.with(|flag| {
        let mut loaded = flag.borrow_mut();
        if *loaded {
            return;
        }
        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css, RECAP_CSS);
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        *loaded = true;
    });
}

pub struct RecapCard {
    root: gtk4::Revealer,
    title: gtk4::Label,
    lines_box: gtk4::Box,
    hint: gtk4::Label,
    shown: Cell<bool>,
    gen: Rc<Cell<u64>>,
    last_title: RefCell<String>,
    last_lines: Cell<usize>,
    last_command: RefCell<Option<String>>,
}

impl RecapCard {
    pub fn new() -> Rc<Self> {
        load_recap_css();
        let root = gtk4::Revealer::new();
        root.set_transition_type(gtk4::RevealerTransitionType::Crossfade);
        root.set_transition_duration(300);
        root.set_reveal_child(false);
        root.set_can_target(false);
        root.set_halign(gtk4::Align::Start);
        root.set_valign(gtk4::Align::End);
        root.set_margin_start(24);
        root.set_margin_bottom(24);

        let card = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        card.add_css_class("vaanam-peek");
        card.set_can_target(false);
        crate::a11y::part(&card, gtk4::AccessibleRole::Status, "While you were away");

        let title = gtk4::Label::new(None);
        title.add_css_class("vaanam-recap-title");
        title.set_xalign(0.0);
        title.set_can_target(false);

        let lines_box = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        lines_box.set_can_target(false);

        let hint = gtk4::Label::new(None);
        hint.add_css_class("vaanam-recap-hint");
        hint.set_xalign(0.0);
        hint.set_can_target(false);
        hint.set_visible(false);

        card.append(&title);
        card.append(&lines_box);
        card.append(&hint);
        root.set_child(Some(&card));

        Rc::new(RecapCard {
            root,
            title,
            lines_box,
            hint,
            shown: Cell::new(false),
            gen: Rc::new(Cell::new(0)),
            last_title: RefCell::new(String::new()),
            last_lines: Cell::new(0),
            last_command: RefCell::new(None),
        })
    }

    pub fn widget(&self) -> &gtk4::Revealer {
        &self.root
    }

    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    pub fn show(
        self: &Rc<Self>,
        title: &str,
        lines: &[String],
        command: Option<&str>,
        accent: &str,
    ) {
        let escaped = glib::markup_escape_text(title);
        let markup = format!("<span foreground=\"{}\">{}</span>", accent, escaped);
        self.title.set_markup(&markup);
        while let Some(child) = self.lines_box.first_child() {
            self.lines_box.remove(&child);
        }
        for line in lines {
            let l = gtk4::Label::new(Some(line));
            l.add_css_class("vaanam-recap-line");
            l.set_xalign(0.0);
            l.set_can_target(false);
            self.lines_box.append(&l);
        }
        match command {
            Some(_) => {
                self.hint.set_text("\u{21e5}  go there");
                self.hint.set_visible(true);
            }
            None => {
                self.hint.set_visible(false);
            }
        }
        *self.last_title.borrow_mut() = title.to_string();
        self.last_lines.set(lines.len());
        *self.last_command.borrow_mut() = command.map(|s| s.to_string());
        let mut spoken = title.to_string();
        for line in lines {
            spoken.push_str(". ");
            spoken.push_str(line);
        }
        crate::a11y::say(&self.root, &spoken, false);
        self.shown.set(true);
        self.root.set_reveal_child(true);
        let g = self.gen.clone();
        let my = g.get().wrapping_add(1);
        g.set(my);
        let weak = Rc::downgrade(self);
        crate::timers::timeout_add_local_once(std::time::Duration::from_secs(12), move || {
            if g.get() != my {
                return;
            }
            if let Some(card) = weak.upgrade() {
                card.hide();
            }
        });
    }

    pub fn hide(&self) {
        let g = self.gen.clone();
        g.set(g.get().wrapping_add(1));
        self.root.set_reveal_child(false);
        self.shown.set(false);
    }

    pub fn state_line(&self) -> String {
        let title = self.last_title.borrow().clone();
        let lines = self.last_lines.get();
        let cmd = self
            .last_command
            .borrow()
            .clone()
            .unwrap_or_else(|| "-".to_string());
        format!(
            "shown={} title=\"{}\" lines={} command={}",
            self.shown.get(),
            title,
            lines,
            cmd
        )
    }
}

/// Shell-quote a path for `cd`. Delegates to `dropin::quote`, which also
/// protects a relative name that starts with `-` (e.g. `./-dir`).
pub fn quote(path: &str) -> String {
    dropin::quote(path)
}

pub struct Stars {
    pub view: Rc<StarView>,
    pub day: Cell<i32>,
    fade_widgets: RefCell<Vec<gtk4::Widget>>,
}

impl Stars {
    pub fn new(theme: &'static crate::themes::Theme) -> Rc<Self> {
        let view = StarView::new();
        view.set_colors(theme.accent, theme.cursor);
        Rc::new(Stars {
            view,
            day: Cell::new(0),
            fade_widgets: RefCell::new(Vec::new()),
        })
    }

    /// Widgets that fade out while the map is open (terminal row, top bar).
    pub fn set_fade_widgets(&self, widgets: Vec<gtk4::Widget>) {
        *self.fade_widgets.borrow_mut() = widgets;
    }

    fn fade_out(&self) {
        for w in self.fade_widgets.borrow().iter() {
            w.set_opacity(0.0);
        }
    }

    fn fade_in(&self) {
        for w in self.fade_widgets.borrow().iter() {
            w.set_opacity(1.0);
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Start of the work day: 04:00 local time. A person who works at 00:16
/// still belongs to the evening before.
pub fn work_day_start(now: i64, off: i64) -> i64 {
    cmdlog::day_start(now - 4 * 3600, off) + 4 * 3600
}

fn utc_offset_now() -> i64 {
    match glib::DateTime::now_local() {
        Ok(dt) => dt.utc_offset().as_seconds(),
        Err(_) => 0,
    }
}

pub(crate) fn star_to_item(s: &Star) -> Item {
    (s.t, s.ms, s.exit, s.line.clone(), s.cwd.clone())
}

fn test_stars(now: i64) -> Vec<Star> {
    let folders = ["/home/u/proj", "/home/u/src", "/home/u/tmp", "/home/u/docs"];
    let cmds = [
        "git status",
        "ls -la",
        "cargo build",
        "cargo test",
        "git diff",
        "git log --oneline",
        "cargo run",
        "make",
        "grep -rn TODO .",
        "git add -A",
        "git commit -m wip",
        "cargo clippy",
        "find . -name '*.rs'",
        "wc -l src/main.rs",
        "git push",
    ];
    let mut out = Vec::with_capacity(60);
    let span = 9 * 3600i64;
    for i in 0..60i64 {
        let t = now - span + (i * span) / 60;
        let cwd = folders[(i as usize) % folders.len()].to_string();
        let line = cmds[(i as usize) % cmds.len()].to_string();
        let exit = if i % 7 == 0 { 1 } else { 0 };
        let ms = 100 + (i * 37) % 5000;
        out.push(Star {
            t,
            ms,
            exit,
            line,
            cwd,
        });
    }
    out
}

pub fn items_for_day(day_start_ts: i64, now: i64, off: i64) -> Vec<Item> {
    let test = std::env::var("VAANAM_TEST_STARS")
        .map(|v| v == "1")
        .unwrap_or(false);
    if test {
        if day_start_ts == work_day_start(now, off) {
            return test_stars(now).iter().map(star_to_item).collect();
        }
        return Vec::new();
    }
    let path = crate::focus_data_dir().join("day.jsonl");
    let mut store = cmdlog::DayStore::new(&path, 90);
    store.load(now);
    let from = day_start_ts;
    let to = day_start_ts + 86_400;
    store.between(from, to).into_iter().map(star_to_item).collect()
}

fn day_sentence_and_facts(now: i64, off: i64, home: &str) -> (String, String) {
    let test = std::env::var("VAANAM_TEST_RECAP")
        .map(|v| v == "1")
        .unwrap_or(false);
    let owned: Vec<(i64, i64, i32, String, String)> = if test {
        recap_test_rows(now)
            .into_iter()
            .map(|(t, ms, exit, line, cwd)| {
                (t, ms, exit, line.to_string(), cwd.to_string())
            })
            .collect()
    } else {
        let path = crate::focus_data_dir().join("day.jsonl");
        let mut store = cmdlog::DayStore::new(&path, 90);
        store.load(now);
        let today = work_day_start(now, off);
        store
            .between(today, today + 86_400)
            .into_iter()
            .map(|s| (s.t, s.ms, s.exit, s.line.clone(), s.cwd.clone()))
            .collect()
    };
    let rows: Vec<recap::Row> = owned
        .iter()
        .map(|(t, ms, exit, line, cwd)| (*t, *ms, *exit, line.as_str(), cwd.as_str()))
        .collect();
    match recap::day(&rows, off, home) {
        Some(d) => {
            let facts: Vec<String> = d
                .facts
                .iter()
                .map(|(k, v)| format!("{} {}", k, v))
                .collect();
            (d.sentence, facts.join(" \u{00b7} "))
        }
        None => (String::new(), String::new()),
    }
}

fn test_recap_rows(now: i64) -> Vec<recap::Row<'static>> {
    let mut out = Vec::with_capacity(40);
    let base = now - 14 * 3600;
    for i in 0..40i64 {
        let t = base + i * 60;
        let line: &'static str = if i == 37 || i == 38 || i == 39 {
            "cargo test"
        } else {
            "git status"
        };
        let exit = if i == 37 || i == 38 || i == 39 { 1 } else { 0 };
        let ms = 1000 + (i * 1371) % 89000;
        out.push((t, ms, exit, line, "~/proj"));
    }
    out
}

fn recap_rows_for_test(now: i64) -> Vec<recap::Row<'static>> {
    test_recap_rows(now)
}

fn day_title(day_start_ts: i64, today_start: i64) -> String {
    if day_start_ts == today_start {
        return "Today".to_string();
    }
    if day_start_ts == today_start - 86_400 {
        return "Yesterday".to_string();
    }
    match glib::DateTime::from_unix_local(day_start_ts) {
        Ok(dt) => {
            let s = dt
                .format("%A %e %B")
                .map(|g| g.to_string())
                .unwrap_or_default();
            s.replace("  ", " ")
        }
        Err(_) => "Earlier".to_string(),
    }
}

fn copy_clipboard(text: &str) {
    if let Some(display) = gtk4::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

/// Actions that only make sense while typing at a shell prompt.
const TYPING_ONLY: &[&str] = &[
    "ghost-accept",
    "ghost-word",
    "ghost-hide",
    "plain-english",
    "resolve",
    "word-move",
    "line-move",
    "word-delete",
    "line-delete",
    "goto-tab",
    "palette",
];

/// Actions shown first on an empty query, in this order.
const EMPTY_FIRST: &[&str] = &[
    "starmap",
    "split-right",
    "new-tab",
    "ssh",
    "teach-shell",
    "ask-ai",
    "find",
    "focus-start-15",
    "next-sky",
];

/// True when an action id is one of the typing-only ones.
fn is_typing_only(id: &str) -> bool {
    TYPING_ONLY.contains(&id)
}

/// Keep a command line only if it has a chance to work again.
/// `runs` is the number of times it ran, `last_exit` the exit code of the
/// last run (None when it never ended).
fn command_worth_offering(runs: u32, last_exit: Option<i32>) -> bool {
    if last_exit == Some(127) {
        return false;
    }
    if runs < 3 && last_exit != Some(0) {
        return false;
    }
    true
}

/// Filter a list of (line, runs, last_exit) into the lines worth offering.
fn filter_commands(rows: &[(String, u32, Option<i32>)]) -> Vec<String> {
    let mut out = Vec::new();
    for (line, runs, last_exit) in rows {
        if command_worth_offering(*runs, *last_exit) {
            out.push(line.clone());
        }
    }
    out
}

fn on_pick(state: &Rc<RefCell<State>>, line: &str, cwd: &str, how: u8) {
    let stars = state.borrow().stars.clone();
    stars.view.close();
    stars.fade_in();
    match how {
        0 => {
            if line.contains('\n') {
                copy_clipboard(line);
                toast(state, "COPIED \u{00b7} MORE THAN ONE LINE", 2500);
            } else if let Some(term) = active_term(state) {
                term.set_prompt_text(line);
            }
            crate::focus_focus_terminal(state);
        }
        1 => {
            copy_clipboard(line);
            toast(state, "COPIED", 2000);
            crate::focus_focus_terminal(state);
        }
        2 => {
            if crate::flow::is_far_folder(cwd) {
                toast(state, "THIS FOLDER IS ON ANOTHER COMPUTER", 2500);
            } else {
                let cmd = format!("cd {}", quote(cwd));
                if let Some(term) = active_term(state) {
                    term.set_prompt_text(&cmd);
                }
            }
            crate::focus_focus_terminal(state);
        }
        _ => {}
    }
}

fn on_day(state: &Rc<RefCell<State>>, delta: i32) {
    let stars = state.borrow().stars.clone();
    let now = now_secs();
    let off = utc_offset_now();
    let today = work_day_start(now, off);
    let cur = stars.day.get();
    let mut target = cur + delta;
    if target > 0 {
        target = 0;
    }
    if target < -90 {
        target = -90;
    }
    let dir = if delta >= 0 { 1 } else { -1 };
    let mut t = target;
    loop {
        let day_start_ts = today + (t as i64) * 86_400;
        let items = items_for_day(day_start_ts, now, off);
        if !items.is_empty() || t == 0 || t == -90 {
            break;
        }
        t += dir;
        if t > 0 || t < -90 {
            break;
        }
    }
    stars.day.set(t);
    let day_start_ts = today + (t as i64) * 86_400;
    let items = items_for_day(day_start_ts, now, off);
    let title = day_title(day_start_ts, today);
    let home = std::env::var("HOME").unwrap_or_default();
    let (sentence, facts) = day_sentence_and_facts(now, off, &home);
    stars.view.set_day_text(&sentence, &facts);
    stars.view.open(items, &title, now, off, &home);
    stars.fade_out();
}

pub fn open_today(state: &Rc<RefCell<State>>) {
    let stars = state.borrow().stars.clone();
    let now = now_secs();
    let off = utc_offset_now();
    let today = work_day_start(now, off);
    let mut items = items_for_day(today, now, off);
    let mut day_index = 0i32;
    let mut title = "Today".to_string();
    if items.len() < 5 {
        let prev = today - 86_400;
        let earlier = items_for_day(prev, now, off);
        if !earlier.is_empty() {
            items = earlier;
            day_index = -1;
            title = day_title(prev, today);
        }
    }
    stars.day.set(day_index);
    let home = std::env::var("HOME").unwrap_or_default();
    let (sentence, facts) = day_sentence_and_facts(now, off, &home);
    stars.view.set_day_text(&sentence, &facts);
    stars.view.open(items, &title, now, off, &home);
    stars.fade_out();
}

pub fn toggle(state: &Rc<RefCell<State>>) {
    let stars = state.borrow().stars.clone();
    if stars.view.is_open() {
        stars.view.close();
        stars.fade_in();
        crate::focus_focus_terminal(state);
    } else {
        open_today(state);
    }
}

pub fn close(state: &Rc<RefCell<State>>) {
    let stars = state.borrow().stars.clone();
    if stars.view.is_open() {
        stars.view.close();
        stars.fade_in();
    }
    crate::focus_focus_terminal(state);
}

pub fn is_open(state: &Rc<RefCell<State>>) -> bool {
    let stars = state.borrow().stars.clone();
    stars.view.is_open()
}

pub fn key_name(keyval: gtk4::gdk::Key) -> Option<String> {
    use gtk4::gdk::Key;
    match keyval {
        Key::Left => Some("Left".to_string()),
        Key::Right => Some("Right".to_string()),
        Key::Up => Some("Up".to_string()),
        Key::Down => Some("Down".to_string()),
        Key::Return | Key::KP_Enter => Some("Enter".to_string()),
        Key::Escape => Some("Esc".to_string()),
        Key::BackSpace => Some("Backspace".to_string()),
        _ => keyval.to_unicode().map(|c| c.to_string()),
    }
}

pub fn send_key(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let stars = state.borrow().stars.clone();
    if !stars.view.is_open() {
        return false;
    }
    if name == "Esc" {
        let has_filter = !stars.view.state_line().contains("filter=\"\"");
        if has_filter {
            stars.view.set_filter("");
            return true;
        }
        stars.view.close();
        stars.fade_in();
        crate::focus_focus_terminal(state);
        return true;
    }
    stars.view.key(name)
}

pub fn set_filter(state: &Rc<RefCell<State>>, text: &str) {
    let stars = state.borrow().stars.clone();
    stars.view.set_filter(text);
}

pub fn state_line(state: &Rc<RefCell<State>>) -> String {
    let stars = state.borrow().stars.clone();
    stars.view.state_line()
}

fn short_cwd(cwd: &str, home: &str) -> String {
    crate::starview::short_cwd(cwd, home)
}

fn build_bar_entries(state: &Rc<RefCell<State>>) -> Vec<crate::omni::Entry> {
    let now = now_secs();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut entries: Vec<crate::omni::Entry> = Vec::new();

    {
        let s = state.borrow();
        let mac = crate::os::is_mac();
        for sc in crate::keymap::all() {
            if !crate::is_supported(&sc.id) {
                continue;
            }
            if is_typing_only(&sc.id) {
                continue;
            }
            let detail = crate::keymap::pretty(&crate::keymap::first_key(&sc.id, mac), mac);
            let uses = s.coach.key_uses(&sc.id);
            entries.push(crate::omni::Entry {
                what: crate::omni::What::Action,
                id: sc.id.clone(),
                title: sc.label.clone(),
                detail,
                t: 0,
                uses,
            });
        }
    }

    {
        let flow = state.borrow().flow.clone();
        let stars = flow.stars();
        let mut cmd_entries: Vec<crate::omni::Entry> = Vec::new();
        // Per-line run count and last exit code, newest first.
        let mut stats: std::collections::HashMap<String, (u32, Option<i32>)> =
            std::collections::HashMap::new();
        for s in &stars {
            if crate::flow::is_far_folder(&s.cwd) {
                continue;
            }
            let e = stats.entry(s.line.clone()).or_insert((0, None));
            e.0 += 1;
            if e.1.is_none() {
                e.1 = Some(s.exit);
            }
        }
        let mut seen_lines: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut rows: Vec<(String, u32, Option<i32>)> = Vec::new();
        let mut row_meta: std::collections::HashMap<String, (String, i64)> =
            std::collections::HashMap::new();
        for s in &stars {
            if crate::flow::is_far_folder(&s.cwd) {
                continue;
            }
            if crate::history::is_secret_line(&s.line) {
                continue;
            }
            if !seen_lines.insert(s.line.clone()) {
                continue;
            }
            let (runs, last_exit) = stats.get(&s.line).copied().unwrap_or((1, Some(s.exit)));
            rows.push((s.line.clone(), runs, last_exit));
            let detail = format!("{} {}", short_cwd(&s.cwd, &home), crate::omni::ago(s.t, now));
            row_meta.insert(s.line.clone(), (detail, s.t));
        }
        let eng = state.borrow().engine.clone();
        let hist = eng.borrow().recent_history(5000);
        for line in hist {
            if crate::history::is_secret_line(&line) {
                continue;
            }
            if !seen_lines.insert(line.clone()) {
                continue;
            }
            let (runs, last_exit) = stats.get(&line).copied().unwrap_or((0, None));
            rows.push((line, runs, last_exit));
        }
        for line in filter_commands(&rows) {
            let (detail, t) = row_meta
                .get(&line)
                .cloned()
                .unwrap_or_else(|| (String::new(), 0));
            cmd_entries.push(crate::omni::Entry {
                what: crate::omni::What::Command,
                id: line.clone(),
                title: line,
                detail,
                t,
                uses: 0,
            });
        }
        entries.extend(crate::omni::fold(cmd_entries));
    }

    for h in crate::ssh_hosts() {
        entries.push(crate::omni::Entry {
            what: crate::omni::What::Host,
            id: h.clone(),
            title: h,
            detail: "ssh".to_string(),
            t: 0,
            uses: 0,
        });
    }

    {
        let flow = state.borrow().flow.clone();
        let mut stars = flow.stars();
        stars.sort_by(|a, b| b.t.cmp(&a.t));
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut folders: Vec<(String, i64)> = Vec::new();
        for s in &stars {
            if s.cwd.is_empty() {
                continue;
            }
            if crate::flow::is_far_folder(&s.cwd) {
                continue;
            }
            if seen.insert(s.cwd.clone()) {
                folders.push((s.cwd.clone(), s.t));
                if folders.len() >= 200 {
                    break;
                }
            }
        }
        for (cwd, t) in folders {
            let detail = crate::omni::ago(t, now);
            entries.push(crate::omni::Entry {
                what: crate::omni::What::Folder,
                id: cwd.clone(),
                title: short_cwd(&cwd, &home),
                detail,
                t,
                uses: 0,
            });
        }
    }

    for name in crate::themes::choices() {
        entries.push(crate::omni::Entry {
            what: crate::omni::What::Sky,
            id: name.to_string(),
            title: name.to_string(),
            detail: String::new(),
            t: 0,
            uses: 0,
        });
    }

    entries.extend(crate::colourglue::bar_entries(state));

    {
        let tasks = crate::extras2::project_tasks(state);
        entries.extend(tasks);
    }

    {
        let snips = crate::extras2::snippet_entries();
        entries.extend(snips);
    }

    // On an empty query the first rows are the most useful actions.
    let mut first: Vec<crate::omni::Entry> = Vec::new();
    let mac = crate::os::is_mac();
    for id in EMPTY_FIRST.iter() {
        if let Some(sc) = crate::keymap::get(id) {
            if !crate::is_supported(id) || is_typing_only(id) {
                continue;
            }
            let detail = crate::keymap::pretty(&crate::keymap::first_key(id, mac), mac);
            let uses = state.borrow().coach.key_uses(id);
            first.push(crate::omni::Entry {
                what: crate::omni::What::Action,
                id: sc.id.clone(),
                title: sc.label.clone(),
                detail,
                t: 0,
                uses,
            });
        }
    }
    if !first.is_empty() {
        let mut merged = first;
        merged.extend(entries);
        entries = merged;
    }

    entries.extend(crate::paneglue::tab_entries(state));
    entries.extend(crate::windowglue::bar_entries());

    // An action id may appear only once; keep the first.
    let mut seen_actions: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut deduped: Vec<crate::omni::Entry> = Vec::with_capacity(entries.len());
    for e in entries {
        if matches!(e.what, crate::omni::What::Action) {
            if !seen_actions.insert(e.id.clone()) {
                continue;
            }
        }
        deduped.push(e);
    }
    deduped
}

fn run_bar_entry(state: &Rc<RefCell<State>>, entry: &crate::omni::Entry, alt: bool) {
    let omni = state.borrow().omni.clone();
    omni.close();
    match entry.what {
        crate::omni::What::Action => {
            crate::run_action(state, &entry.id, None, crate::coach::Via::Overlay);
        }
        crate::omni::What::Command | crate::omni::What::Task => {
            if alt {
                let cwd = active_term(state).and_then(|t| t.base_dir());
                crate::add_tab(state, cwd.as_deref(), None);
                if let Some(t) = active_term(state) {
                    t.set_prompt_text(&entry.id);
                }
            } else if let Some(t) = active_term(state) {
                t.set_prompt_text(&entry.id);
            }
        }
        crate::omni::What::Snippet => {
            crate::extras2::take_snippet(state, &entry.id);
        }
        crate::omni::What::Host => {
            let data_dir = crate::focus_data_dir();
            crate::sshpick::remember(&data_dir, &entry.id);
            let ssh_command = state.borrow().cfg.ssh_command.clone();
            match crate::sshpick::ssh_command(&ssh_command, &entry.id) {
                Some(cmd) => {
                    crate::add_tab(state, None, Some(&cmd));
                    crate::coach_after(state, "ssh", crate::coach::Via::Click);
                }
                None => toast(state, "NOT A VALID HOST NAME", 2500),
            }
        }
        crate::omni::What::Folder => {
            if !std::path::Path::new(&entry.id).is_dir() {
                toast(state, "FOLDER IS GONE", 2500);
            } else if alt {
                crate::add_tab(state, Some(&entry.id), None);
            } else if let Some(t) = active_term(state) {
                let cmd = format!("cd {}", quote(&entry.id));
                t.set_prompt_text(&cmd);
            }
        }
        crate::omni::What::Sky => {
            crate::set_theme_by_name(state, &entry.id);
        }
        crate::omni::What::Tab => {
            crate::paneglue::go(state, &entry.id);
            return;
        }
        crate::omni::What::Answer => {
            copy_clipboard(&entry.id);
            toast(state, &format!("COPIED {}", entry.id), 2000);
        }
    }
    crate::focusglue::focus_terminal_if_free(state);
}

pub fn open_bar(state: &Rc<RefCell<State>>) {
    let omni = state.borrow().omni.clone();
    let entries = build_bar_entries(state);
    let now = now_secs();
    omni.open(entries, now, "");
    // The answerer is set here too, so a bar opened before wire_bar still
    // answers arithmetic.
    omni.set_answerer(move |text| {
        if !text.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        let now = now_secs();
        let off = utc_offset_now();
        if let Some(a) = crate::calc::answer(text, now, off) {
            return Some((format!("= {}", a.value), "\u{21a9} copy".to_string()));
        }
        let with_eq = format!("={}", text);
        if let Some(a) = crate::calc::answer(&with_eq, now, off) {
            return Some((format!("= {}", a.value), "\u{21a9} copy".to_string()));
        }
        None
    });
}

pub fn toggle_bar(state: &Rc<RefCell<State>>) {
    if is_bar_open(state) {
        close_bar(state);
    } else {
        open_bar(state);
    }
}

pub fn close_bar(state: &Rc<RefCell<State>>) {
    let omni = state.borrow().omni.clone();
    if omni.is_open() {
        omni.close();
    }
    crate::focus_focus_terminal(state);
}

pub fn is_bar_open(state: &Rc<RefCell<State>>) -> bool {
    let omni = state.borrow().omni.clone();
    omni.is_open()
}

pub fn bar_key(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let omni = state.borrow().omni.clone();
    if !omni.is_open() {
        return false;
    }
    omni.key(name)
}

pub fn bar_set_query(state: &Rc<RefCell<State>>, text: &str) {
    let omni = state.borrow().omni.clone();
    if !omni.is_open() {
        open_bar(state);
    }
    omni.set_query(text);
}

pub fn bar_state_line(state: &Rc<RefCell<State>>) -> String {
    let omni = state.borrow().omni.clone();
    omni.state_line()
}

pub fn wire_bar(state: &Rc<RefCell<State>>) {
    let omni = state.borrow().omni.clone();
    omni.set_answerer(move |text| {
        if !text.chars().any(|c| c.is_ascii_digit()) {
            return None;
        }
        let now = now_secs();
        let off = utc_offset_now();
        if let Some(a) = crate::calc::answer(text, now, off) {
            return Some((format!("= {}", a.value), "\u{21a9} copy".to_string()));
        }
        let with_eq = format!("={}", text);
        if let Some(a) = crate::calc::answer(&with_eq, now, off) {
            return Some((format!("= {}", a.value), "\u{21a9} copy".to_string()));
        }
        None
    });
    {
        let st = state.clone();
        omni.connect_run(move |entry, alt| {
 crate::crash::guard("run", || {
            run_bar_entry(&st, entry, alt);
        });
});
    }
    {
        let st = state.clone();
        omni.connect_closed(move || {
 crate::crash::guard("closed", || {
            crate::focus_focus_terminal(&st);
        });
});
    }
}

pub fn wire(state: &Rc<RefCell<State>>) {
    let stars = state.borrow().stars.clone();
    {
        let st = state.clone();
        stars.view.connect_pick(move |line, cwd, how| {
 crate::crash::guard("pick", || {
            on_pick(&st, line, cwd, how);
        });
});
    }
    {
        let st = state.clone();
        let stars_c = stars.clone();
        stars.view.connect_closed(move || {
 crate::crash::guard("closed", || {
            stars_c.fade_in();
            crate::focus_focus_terminal(&st);
        });
});
    }
    {
        let st = state.clone();
        stars.view.connect_day(move |delta| {
 crate::crash::guard("day", || {
            on_day(&st, delta);
        });
});
    }
}

/// Byte offset of the character that covers `char_col` cells in `line`.
/// Wide characters take two cells (ansi::width). A column in the middle of a
/// wide character maps to the start of that character.
pub fn byte_col(line: &str, char_col: usize) -> usize {
    if char_col == 0 {
        return 0;
    }
    let mut cells = 0usize;
    for (idx, ch) in line.char_indices() {
        let w = crate::ansi::width(&ch.to_string()).max(1);
        if cells + w > char_col {
            return idx;
        }
        cells += w;
    }
    line.len()
}

fn is_remote_term(term: &Term) -> bool {
    term.place().far().is_some()
        || crate::os::foreground_name(term.pid())
            .is_some_and(|n| n.trim_start_matches('-') == "telnet")
}

fn cell_at(term: &Term, x: f64, y: f64) -> (i64, i64) {
    let t = term.widget();
    let cw = t.char_width() as f64;
    let ch = t.char_height() as f64;
    if cw <= 0.0 || ch <= 0.0 {
        return (0, 0);
    }
    let top = crate::term::top_row(t);
    let col = (x / cw).floor() as i64;
    let row = top.floor() as i64 + (y / ch).floor() as i64;
    (col.max(0), row.max(0))
}

fn hover_path_at(term: &Term, x: f64, y: f64) -> Option<std::path::PathBuf> {
    if is_remote_term(term) {
        return None;
    }
    let t = term.widget();
    let cols = t.column_count();
    if cols <= 0 {
        return None;
    }
    let (col, row) = cell_at(term, x, y);
    if row < 0 {
        return None;
    }
    let (text, _len) = t.text_range_format(vte4::Format::Text, row, 0, row, cols);
    let line = text.map(|s| s.to_string()).unwrap_or_default();
    let bcol = byte_col(&line, col.max(0) as usize);
    let cands = peek::candidates(&line, bcol);
    if cands.is_empty() {
        return None;
    }
    let cwd = term.cwd().unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    peek::resolve(&cands, &cwd, &home)
}

fn hover_show(state: &Rc<RefCell<State>>, term: &Rc<Term>, x: f64, y: f64) -> Option<String> {
    let path = hover_path_at(term, x, y)?;
    let now = now_secs();
    let card = state.borrow().peek_card.clone();
    let gen = state.borrow().peek_gen.clone();
    let my_gen = gen.get();
    let window = state.borrow().window.clone();
    let point = gtk4::graphene::Point::new(x as f32, y as f32);
    let (wx, wy) = match term.widget().compute_point(&window, &point) {
        Some(p) => (p.x() as f64, p.y() as f64),
        None => (x, y),
    };
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    let card_c = card.clone();
    let path_c = path.clone();
    let (tx, rx) = std::sync::mpsc::channel::<Option<peek::Peeked>>();
    std::thread::spawn(move || {
        let looked = peek::look(&path_c, now);
        let _ = tx.send(looked);
    });
    crate::timers::timeout_add_local(std::time::Duration::from_millis(20), move || {
        match rx.try_recv() {
            Ok(looked) => {
                if gen.get() != my_gen {
                    return glib::ControlFlow::Break;
                }
                match looked {
                    Some(p) => card_c.show(&p, wx + 12.0, wy + 12.0, w, h),
                    None => card_c.hide_because("gen"),
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
    Some(path.to_string_lossy().to_string())
}

/// Script step `hover:<x>,<y>`: run the hover lookup synchronously and print
/// the resolved path (or `-`).
pub fn hover_at(state: &Rc<RefCell<State>>, x: f64, y: f64) -> Option<String> {
    let term = active_term(state)?;
    let path = hover_path_at(&term, x, y)?;
    let _ = hover_show(state, &term, x, y);
    Some(path.to_string_lossy().to_string())
}

/// Drop files onto a terminal: same text as the `drop:` script step.
pub fn drop_paths(state: &Rc<RefCell<State>>, term: &Rc<Term>, paths: &[(String, bool)]) {
    let text = {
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
        dropin::text_for(paths, line.as_deref())
    };
    if text.is_empty() {
        return;
    }
    term.feed_text(&text);
    crate::focus_focus_terminal(state);
}

/// Wire hover peek, click-to-open and drop for one terminal.
pub fn wire_term_pointer(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let pending: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let last_cell: Rc<Cell<Option<(i64, i64)>>> = Rc::new(Cell::new(None));
    let last_pos: Rc<Cell<(f64, f64)>> = Rc::new(Cell::new((0.0, 0.0)));
    let hover_open: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let mod_down: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let arm: Rc<dyn Fn(f64, f64)> = {
        let pending_c = pending.clone();
        let hover_open_c = hover_open.clone();
        let st_w = Rc::downgrade(state);
        let term_w = Rc::downgrade(term);
        Rc::new(move |x: f64, y: f64| {
            peek::trace("arm");
            if let Some(id) = pending_c.take() {
                id.stop();
            }
            let pending2 = pending_c.clone();
            let hover_open2 = hover_open_c.clone();
            let st2 = st_w.clone();
            let term2 = term_w.clone();
            let id = crate::timers::timeout_add_local_once(
                std::time::Duration::from_millis(180),
                move || {
                    pending2.set(None);
                    let st = match st2.upgrade() {
                        Some(s) => s,
                        None => return,
                    };
                    let term = match term2.upgrade() {
                        Some(t) => t,
                        None => return,
                    };
                    let path = hover_show(&st, &term, x, y);
                    peek::trace(&format!(
                        "fire path={}",
                        path.as_deref().unwrap_or("-")
                    ));
                    if path.is_some() {
                        hover_open2.set(true);
                    }
                },
            );
            pending_c.set(Some(id));
        })
    };

    let motion = gtk4::EventControllerMotion::new();
    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        let pending_c = pending.clone();
        let last_cell_c = last_cell.clone();
        let last_pos_c = last_pos.clone();
        let hover_open_c = hover_open.clone();
        let mod_down_c = mod_down.clone();
        let arm_c = arm.clone();
        motion.connect_motion(move |ctl, x, y| {
 crate::crash::guard("motion", || {
            let (lx, ly) = last_pos_c.get();
            if (x - lx).abs() <= 0.5 && (y - ly).abs() <= 0.5 {
                return;
            }
            last_pos_c.set((x, y));
            let mods = ctl.current_event_state();
            let mac = crate::os::is_mac();
            let wanted = if mac {
                mods.contains(gtk4::gdk::ModifierType::SUPER_MASK)
                    || mods.contains(gtk4::gdk::ModifierType::META_MASK)
            } else {
                mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
            };
            let term_c = match term_w.upgrade() {
                Some(t) => t,
                None => return,
            };
            let cell = cell_at(&term_c, x, y);
            peek::trace(&format!(
                "motion x={:.1} y={:.1} wanted={} mod_down={} cell={},{}",
                x,
                y,
                wanted,
                mod_down_c.get(),
                cell.0,
                cell.1
            ));
            if !wanted && !mod_down_c.get() {
                if let Some(id) = pending_c.take() {
                    id.stop();
                }
                last_cell_c.set(None);
                if hover_open_c.get() {
                    let card = st.borrow().peek_card.clone();
                    card.hide_because("motion-nomod");
                    hover_open_c.set(false);
                }
                return;
            }
            if last_cell_c.get() == Some(cell) {
                return;
            }
            last_cell_c.set(Some(cell));
            arm_c(x, y);
        });
});
    }
    {
        let st = state.clone();
        let pending_c = pending.clone();
        let last_cell_c = last_cell.clone();
        let hover_open_c = hover_open.clone();
        let motion_w = motion.clone();
        motion.connect_leave(move |ctl| {
 crate::crash::guard("leave", || {
            if let Some(id) = pending_c.take() {
                id.stop();
            }
            last_cell_c.set(None);
            if !hover_open_c.get() {
                return;
            }
            let ctl_c = ctl.clone();
            let st_c = st.clone();
            let hover_open_c2 = hover_open_c.clone();
            let motion_w2 = motion_w.clone();
            crate::timers::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                let _ = &motion_w2;
                let contains = ctl_c.contains_pointer();
                peek::trace(&format!("leave contains={}", contains));
                if contains {
                    return;
                }
                if !hover_open_c2.get() {
                    return;
                }
                let card = st_c.borrow().peek_card.clone();
                card.hide_because("leave");
                hover_open_c2.set(false);
            });
        });
});
    }
    term.widget().add_controller(motion);

    // Modifier release hides a hover card; modifier press starts the timer
    // with the last known pointer position.
    let key = gtk4::EventControllerKey::new();
    key.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        let pending_c = pending.clone();
        let last_cell_c = last_cell.clone();
        let last_pos_c = last_pos.clone();
        let hover_open_c = hover_open.clone();
        let mod_down_c = mod_down.clone();
        let arm_c = arm.clone();
        key.connect_key_pressed(move |_ctl, keyval, _kc, _mods| crate::crash::guard("key_pressed", || {
            peek::trace(&format!("key {} pressed", crate::normalize_key(keyval)));
            let mac = crate::os::is_mac();
            if !is_wanted_mod(keyval, mac) {
                if hover_open_c.get() {
                    let card = st.borrow().peek_card.clone();
                    card.hide_because("key");
                    hover_open_c.set(false);
                }
                if let Some(id) = pending_c.take() {
                    id.stop();
                }
                last_cell_c.set(None);
                return glib::Propagation::Proceed;
            }
            mod_down_c.set(true);
            let term_c = match term_w.upgrade() {
                Some(t) => t,
                None => return glib::Propagation::Proceed,
            };
            let (px, py) = last_pos_c.get();
            let cell = cell_at(&term_c, px, py);
            if last_cell_c.get() == Some(cell) {
                return glib::Propagation::Proceed;
            }
            last_cell_c.set(Some(cell));
            arm_c(px, py);
            glib::Propagation::Proceed
        }).unwrap_or(glib::Propagation::Proceed));
    }
    {
        let st = state.clone();
        let pending_c = pending.clone();
        let last_cell_c = last_cell.clone();
        let hover_open_c = hover_open.clone();
        let mod_down_c = mod_down.clone();
        key.connect_key_released(move |_ctl, keyval, _kc, _mods| {
 crate::crash::guard("key_released", || {
            peek::trace(&format!("key {} released", crate::normalize_key(keyval)));
            let mac = crate::os::is_mac();
            if !is_wanted_mod(keyval, mac) {
                return;
            }
            mod_down_c.set(false);
            if let Some(id) = pending_c.take() {
                id.stop();
            }
            last_cell_c.set(None);
            if hover_open_c.get() {
                let card = st.borrow().peek_card.clone();
                card.hide_because("release");
                hover_open_c.set(false);
            }
        });
});
    }
    term.widget().add_controller(key);

    // Window focus loss clears the modifier flag.
    {
        let mod_down_c = mod_down.clone();
        let st = state.clone();
        let hover_open_c = hover_open.clone();
        let window = state.borrow().window.clone();
        let focus = gtk4::EventControllerFocus::new();
        focus.connect_leave(move |_| {
 crate::crash::guard("leave", || {
            peek::trace("focus-leave");
            mod_down_c.set(false);
            if hover_open_c.get() {
                let card = st.borrow().peek_card.clone();
                card.hide_because("focus");
                hover_open_c.set(false);
            }
        });
});
        window.add_controller(focus);
    }

    // Scroll hides a hover card. The adjustment also changes when the
    // terminal adds a line, so hide only on a real scroll of at least one row.
    {
        let st = state.clone();
        let pending_c = pending.clone();
        let last_cell_c = last_cell.clone();
        let term_w = Rc::downgrade(term);
        let adj = term.widget().vadjustment();
        if let Some(a) = adj {
            let opened_at: Rc<Cell<Option<f64>>> = Rc::new(Cell::new(None));
            let opened_at_c = opened_at.clone();
            let hover_open_c2 = hover_open.clone();
            a.connect_value_changed(move |_adj| {
 crate::crash::guard("value_changed", || {
                let Some(term_c) = term_w.upgrade() else { return; };
                let cur = crate::term::top_row(term_c.widget());
                if !hover_open_c2.get() {
                    opened_at_c.set(Some(cur));
                    return;
                }
                let base = match opened_at_c.get() {
                    Some(v) => v,
                    None => {
                        opened_at_c.set(Some(cur));
                        return;
                    }
                };
                if (cur - base).abs() < 1.0 {
                    return;
                }
                opened_at_c.set(Some(cur));
                if let Some(id) = pending_c.take() {
                    id.stop();
                }
                last_cell_c.set(None);
                let card = st.borrow().peek_card.clone();
                card.hide_because("scroll");
                hover_open_c2.set(false);
            });
});
        }
    }

    // Drop files or text onto the terminal.
    {
        let st = state.clone();
        let term_w = Rc::downgrade(term);
        dropin::attach(term.widget(), move |dropped| {
            let term_c = match term_w.upgrade() {
                Some(t) => t,
                None => return,
            };
            match dropped {
                dropin::Dropped::Files(paths) => {
                    drop_paths(&st, &term_c, &paths);
                }
                dropin::Dropped::Text(text) => {
                    let clean = dropin::clean_text(&text);
                    if clean.is_empty() {
                        return;
                    }
                    let _ = term_c.paste_check(&clean);
                    crate::focus_focus_terminal(&st);
                }
            }
        });
    }
}

/// True when `keyval` is the modifier that opens the hover peek on this
/// platform: Control on Linux, Super/Meta on macOS.
fn is_wanted_mod(keyval: gtk4::gdk::Key, mac: bool) -> bool {
    if mac {
        matches!(
            keyval,
            gtk4::gdk::Key::Super_L
                | gtk4::gdk::Key::Super_R
                | gtk4::gdk::Key::Meta_L
                | gtk4::gdk::Key::Meta_R
        )
    } else {
        matches!(
            keyval,
            gtk4::gdk::Key::Control_L | gtk4::gdk::Key::Control_R
        )
    }
}

pub fn recap_test_rows(now: i64) -> Vec<recap::Row<'static>> {
    recap_rows_for_test(now)
}

pub fn peek_action(state: &Rc<RefCell<State>>) {
    let card = state.borrow().peek_card.clone();
    if card.is_open() {
        card.hide_because("toggle");
        crate::bump_peek_gen(state);
        return;
    }
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    if crate::remoteglue::refuse_far(state, &term) {
        return;
    }
    let prompt = term.ghost().prompt_text().unwrap_or_default();
    let text = term.recent_text(30);
    let cwd = term.cwd().unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let rows: Vec<&str> = text
        .lines()
        .filter(|r| !r.trim().is_empty())
        .filter(|r| prompt.is_empty() || !r.trim_start().starts_with(prompt.trim()))
        .collect();
    let exists = |name: &str| -> Option<bool> {
        let expanded = if name == "~" {
            home.clone()
        } else if let Some(rest) = name.strip_prefix("~/") {
            format!("{}/{}", home, rest)
        } else {
            name.to_string()
        };
        let p = if expanded.starts_with('/') {
            std::path::PathBuf::from(&expanded)
        } else {
            std::path::PathBuf::from(&cwd).join(&expanded)
        };
        std::fs::metadata(&p).ok().map(|m| m.is_dir())
    };
    let name = match peek::last_name(&rows, &exists) {
        Some(n) => n,
        None => {
            toast(state, "NO FILE NAME ON THE SCREEN", 2500);
            return;
        }
    };
    let cands = vec![name];
    let path = match peek::resolve(&cands, &cwd, &home) {
        Some(p) => p,
        None => {
            toast(state, "NO FILE NAME ON THE SCREEN", 2500);
            return;
        }
    };
    let (cx, cy) = term.cursor_pixel().unwrap_or((0.0, 0.0));
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    let now = now_secs();
    let card_c = card.clone();
    let st = state.clone();
    let gen = state.borrow().peek_gen.clone();
    let my_gen = gen.get();
    let (tx, rx) = std::sync::mpsc::channel::<Option<peek::Peeked>>();
    std::thread::spawn(move || {
        let looked = peek::look(&path, now);
        let _ = tx.send(looked);
    });
    crate::timers::timeout_add_local(std::time::Duration::from_millis(20), move || {
        match rx.try_recv() {
            Ok(looked) => {
                if gen.get() != my_gen {
                    return glib::ControlFlow::Break;
                }
                match looked {
                    Some(p) => card_c.show(&p, cx + 12.0, cy + 12.0, w, h),
                    None => {
                        card_c.hide_because("gen");
                        toast(&st, "NO FILE NAME ON THE SCREEN", 2500);
                    }
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

pub fn peek_path(state: &Rc<RefCell<State>>, path: &str) {
    let card = state.borrow().peek_card.clone();
    if card.is_open() {
        card.hide_because("toggle");
        crate::bump_peek_gen(state);
        return;
    }
    let now = now_secs();
    let (cx, cy) = active_term(state)
        .and_then(|t| t.cursor_pixel())
        .unwrap_or((0.0, 0.0));
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    let p = std::path::PathBuf::from(path);
    let card_c = card.clone();
    let gen = state.borrow().peek_gen.clone();
    let my_gen = gen.get();
    let (tx, rx) = std::sync::mpsc::channel::<Option<peek::Peeked>>();
    std::thread::spawn(move || {
        let looked = peek::look(&p, now);
        let _ = tx.send(looked);
    });
    crate::timers::timeout_add_local(std::time::Duration::from_millis(20), move || {
        match rx.try_recv() {
            Ok(looked) => {
                if gen.get() != my_gen {
                    return glib::ControlFlow::Break;
                }
                match looked {
                    Some(p) => card_c.show(&p, cx + 12.0, cy + 12.0, w, h),
                    None => card_c.hide_because("gen"),
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_plain() {
        assert_eq!(quote("/home/u/proj"), "/home/u/proj");
        assert_eq!(quote(""), "''");
    }

    #[test]
    fn quote_space() {
        assert_eq!(quote("/home/u/my dir"), "'/home/u/my dir'");
    }

    #[test]
    fn quote_single() {
        assert_eq!(quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn test_stars_count() {
        let now = 1_700_000_000;
        let v = test_stars(now);
        assert_eq!(v.len(), 60);
        assert!(v.iter().all(|s| s.t <= now));
        assert!(v.iter().all(|s| s.t >= now - 9 * 3600));
    }

    #[test]
    fn work_day_after_midnight_belongs_to_previous_day() {
        // 00:16 local on 2024-01-02 (UTC offset 0).
        let now = 1_704_153_600 + 16 * 60;
        let off = 0;
        let start = work_day_start(now, off);
        // The work day started at 04:00 on 2024-01-01.
        assert_eq!(start, 1_704_153_600 - 86_400 + 4 * 3600);
        assert!(start <= now);
        assert!(now < start + 86_400);
    }

    #[test]
    fn typing_only_actions_are_left_out() {
        for id in TYPING_ONLY {
            assert!(is_typing_only(id), "{} should be typing-only", id);
        }
        assert!(!is_typing_only("starmap"));
        assert!(!is_typing_only("new-tab"));
    }

    #[test]
    fn command_filter_drops_broken_lines() {
        let rows = vec![
            ("git status".to_string(), 1, Some(0)),
            ("cargo build".to_string(), 1, Some(127)),
            ("make".to_string(), 2, Some(1)),
            ("ls".to_string(), 3, Some(1)),
            ("echo hi".to_string(), 0, None),
        ];
        let out = filter_commands(&rows);
        assert_eq!(out, vec!["git status".to_string(), "ls".to_string()]);
    }

    #[test]
    fn command_filter_keeps_repeated_failures() {
        assert!(command_worth_offering(3, Some(1)));
        assert!(!command_worth_offering(2, Some(1)));
        assert!(!command_worth_offering(5, Some(127)));
        assert!(command_worth_offering(1, Some(0)));
    }

    #[test]
    fn work_day_starts_at_four() {
        // 04:00 local on 2024-01-02 (UTC offset 0).
        let now = 1_704_153_600 + 4 * 3600;
        let off = 0;
        let start = work_day_start(now, off);
        assert_eq!(start, now);
        // One second before 04:00 is still the previous work day.
        let before = work_day_start(now - 1, off);
        assert_eq!(before, now - 86_400);
    }

    #[test]
    fn byte_col_ascii() {
        assert_eq!(byte_col("hello", 0), 0);
        assert_eq!(byte_col("hello", 2), 2);
        assert_eq!(byte_col("hello", 5), 5);
        assert_eq!(byte_col("hello", 9), 5);
    }

    #[test]
    fn byte_col_wide() {
        // Each CJK character is two cells wide.
        let s = "a\u{4e2d}b";
        assert_eq!(byte_col(s, 0), 0);
        assert_eq!(byte_col(s, 1), 1);
        assert_eq!(byte_col(s, 2), 1);
        assert_eq!(byte_col(s, 3), 4);
        // Column 4 is one past the last cell (a=1, CJK=2, b=1), so the
        // offset is the end of the line, not the start of 'b'.
        assert_eq!(byte_col(s, 4), 5);
        assert_eq!(byte_col(s, 5), 5);
    }

    #[test]
    fn byte_col_empty() {
        assert_eq!(byte_col("", 0), 0);
        assert_eq!(byte_col("", 3), 0);
    }
}
