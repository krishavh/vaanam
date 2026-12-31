//! Omni bar: one search field over everything the window knows (GTK 4).
//!
//! `OmniView` is the glass card. `omni.rs` holds the entries and the ranking;
//! this file only draws the bar, keeps the selection and calls back.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, AccessibleRole, Align, Box as GtkBox, Button, Entry, Label, Orientation};

use crate::a11y;
use crate::omni;

#[allow(dead_code)] // omni API: used by tests and the palette
type RunCb = Rc<RefCell<Option<Rc<dyn Fn(&omni::Entry, bool)>>>>;
#[allow(dead_code)] // omni API: used by tests and the palette
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
#[allow(dead_code)] // omni API: used by tests and the palette
type Answerer = Rc<dyn Fn(&str) -> Option<(String, String)>>;

#[allow(dead_code)] // omni API: used by tests and the palette
const MAX_ROWS: usize = 9;
#[allow(dead_code)] // omni API: used by tests and the palette
const SLOW_MS: f64 = 8.0;
#[allow(dead_code)] // omni API: used by tests and the palette
const DELAY_MS: u64 = 40;

const PLACEHOLDER_ALL: &str = "Search everything \u{00b7} > actions \u{00b7} $ commands \u{00b7} @ hosts \u{00b7} ~ folders \u{00b7} : skies";
const PLACEHOLDER_TABS: &str = "Find a tab: type a part of its name or folder";
const NAME_ALL: &str = "Search everything";
const NAME_TABS: &str = "Find a tab";
const HINT_TABS: &str = "\u{23ce} go to the tab \u{00b7} esc";

fn hint_all() -> String {
    let alt = if crate::os::is_mac() {
        "\u{2325}\u{23ce}"
    } else {
        "Alt+\u{23ce}"
    };
    format!("\u{23ce} take \u{00b7} {} run in a new tab \u{00b7} esc", alt)
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Simple word for the kind of an entry, used in the row name.
fn kind_word(what: omni::What) -> &'static str {
    match what {
        omni::What::Action => "action",
        omni::What::Command => "command",
        omni::What::Host => "host",
        omni::What::Folder => "folder",
        omni::What::Sky => "sky",
        omni::What::Snippet => "snippet",
        omni::What::Tab => "tab",
        omni::What::Answer => "answer",
        omni::What::Task => "task",
    }
}

/// Sign shown in the 26 px column for each kind of entry.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn sign_for(what: omni::What) -> &'static str {
    match what {
        omni::What::Action => "\u{2318}",
        omni::What::Command => "$",
        omni::What::Host => "@",
        omni::What::Folder => "~",
        omni::What::Sky => "\u{2726}",
        omni::What::Snippet => "#",
        omni::What::Tab => "\u{25ad}",
        omni::What::Answer => "=",
        omni::What::Task => "\u{25b7}",
    }
}

/// Clamp a byte range to UTF-8 char borders of `s`.
#[allow(dead_code)] // omni API: used by tests and the palette
fn clamp_range(s: &str, start: usize, end: usize) -> (usize, usize) {
    let mut a = start.min(s.len());
    let mut b = end.min(s.len());
    while a > 0 && !s.is_char_boundary(a) {
        a -= 1;
    }
    while b < s.len() && !s.is_char_boundary(b) {
        b += 1;
    }
    if a > b {
        (b, b)
    } else {
        (a, b)
    }
}

/// Merge overlapping or touching byte ranges.
#[allow(dead_code)] // omni API: used by tests and the palette
fn merge_ranges(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_by_key(|r| r.0);
    let mut out = Vec::with_capacity(ranges.len());
    let mut cur = ranges[0];
    for &(s, e) in &ranges[1..] {
        if s <= cur.1 {
            if e > cur.1 {
                cur.1 = e;
            }
        } else {
            out.push(cur);
            cur = (s, e);
        }
    }
    out.push(cur);
    out
}

/// Pango markup for `title` with the marked byte ranges in `accent`.
/// Text is escaped; ranges are clamped to UTF-8 borders.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn build_markup(title: &str, marks: &[(usize, usize)], accent: &str) -> String {
    let mut ranges: Vec<(usize, usize)> = marks
        .iter()
        .map(|&(s, e)| clamp_range(title, s, e))
        .filter(|&(s, e)| s < e)
        .collect();
    ranges = merge_ranges(ranges);
    let mut out = String::new();
    let mut pos = 0usize;
    for (s, e) in ranges {
        if s > pos {
            let esc = glib::markup_escape_text(&title[pos..s]);
            out.push_str(esc.as_str());
        }
        let esc = glib::markup_escape_text(&title[s..e]);
        out.push_str("<span foreground=\"");
        out.push_str(accent);
        out.push_str("\">");
        out.push_str(esc.as_str());
        out.push_str("</span>");
        pos = e;
    }
    if pos < title.len() {
        let esc = glib::markup_escape_text(&title[pos..]);
        out.push_str(esc.as_str());
    }
    out
}

/// Wrap-around selection step. `n` is the number of visible rows.
#[allow(dead_code)] // omni API: used by tests and the palette
fn step_wrap(cur: Option<usize>, delta: i32, n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    match cur {
        Some(i) if i < n => {
            let ni = (i as i32 + delta).rem_euclid(n as i32);
            Some(ni as usize)
        }
        _ => {
            if delta >= 0 {
                Some(0)
            } else {
                Some(n - 1)
            }
        }
    }
}

/// Value of an answer row: drop one leading "=" and the spaces after it.
fn answer_value(text: &str) -> String {
    let t = text.strip_prefix('=').unwrap_or(text);
    t.trim_start_matches(' ').to_string()
}

/// One-line state for tests and the script runner.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn state_line(
    open: bool,
    query: &str,
    hits: &[omni::Hit],
    entries: &[omni::Entry],
    selected: Option<usize>,
) -> String {
    let sel = match selected {
        Some(i) => i as i64,
        None => -1,
    };
    let mut parts: Vec<String> = Vec::new();
    for h in hits.iter().take(5) {
        if let Some(e) = entries.get(h.entry) {
            parts.push(format!("{:?}:{}", e.what, e.title));
        }
    }
    format!(
        "OMNI open={} q=\"{}\" rows={} sel={} [{}]",
        open,
        query,
        hits.len(),
        sel,
        parts.join("|")
    )
}

/// One-line state that includes the answer row, for tests and the script runner.
#[allow(dead_code)] // omni API: used by tests and the palette
pub fn state_line_with_answer(
    open: bool,
    query: &str,
    hits: &[omni::Hit],
    entries: &[omni::Entry],
    selected: Option<usize>,
    answer: Option<&(String, String)>,
) -> String {
    let sel = match selected {
        Some(i) => i as i64,
        None => -1,
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some((title, _)) = answer {
        parts.push(format!("Answer:{}", title));
    }
    for h in hits.iter().take(5) {
        if let Some(e) = entries.get(h.entry) {
            parts.push(format!("{:?}:{}", e.what, e.title));
        }
    }
    let rows = hits.len() + if answer.is_some() { 1 } else { 0 };
    format!(
        "OMNI open={} q=\"{}\" rows={} sel={} [{}]",
        open,
        query,
        rows,
        sel,
        parts.join("|")
    )
}

// ---------------------------------------------------------------------------
// Row widgets
// ---------------------------------------------------------------------------

#[allow(dead_code)] // omni API: used by tests and the palette
struct RowWidgets {
    button: Button,
    sign: Label,
    title: Label,
    detail: Label,
}

// ---------------------------------------------------------------------------
// OmniView
// ---------------------------------------------------------------------------

#[allow(dead_code)] // omni API: used by tests and the palette
pub struct OmniView {
    root: GtkBox,
    entry: Entry,
    list: GtkBox,
    hint: Label,
    rows: RefCell<Vec<RowWidgets>>,
    open: Cell<bool>,
    suppress: Cell<bool>,
    entries: RefCell<Rc<Vec<omni::Entry>>>,
    now: Cell<i64>,
    hits: RefCell<Vec<omni::Hit>>,
    answer: RefCell<Option<(String, String)>>,
    selected: Cell<Option<usize>>,
    accent: RefCell<String>,
    css: gtk4::CssProvider,
    answerer: RefCell<Option<Answerer>>,
    run_cb: RunCb,
    closed_cb: ClosedCb,
    last_search_ms: Cell<f64>,
    delay_source: RefCell<Option<glib::SourceId>>,
    weak: RefCell<Weak<OmniView>>,
    last_said: RefCell<String>,
    kind_tabs: Cell<bool>,
}

#[allow(dead_code)] // omni API: used by tests and the palette
impl OmniView {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 6);
        root.add_css_class("vaanam-keys");
        root.set_halign(Align::Center);
        root.set_valign(Align::Start);
        root.set_margin_top(80);
        root.set_size_request(640, -1);
        root.set_visible(false);
        a11y::part(&root, AccessibleRole::Dialog, "Search everything");

        let entry = Entry::new();
        a11y::name(&entry, NAME_ALL);
        entry.set_placeholder_text(Some(PLACEHOLDER_ALL));
        entry.set_has_frame(false);
        entry.set_hexpand(true);
        entry.add_css_class("vaanam-omni-entry");
        root.append(&entry);

        let list = GtkBox::new(Orientation::Vertical, 2);
        list.set_hexpand(true);
        a11y::role(&list, AccessibleRole::List);
        a11y::name(&list, "Results");
        root.append(&list);

        let hint = Label::new(Some(&hint_all()));
        hint.add_css_class("vaanam-omni-hint");
        hint.set_xalign(0.0);
        hint.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&hint);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css,
            ".vaanam-omni-row { padding: 6px 10px; border-radius: 9px; }\n\
             .vaanam-omni-sel { background-color: rgba(255,255,255,0.08); }\n\
             .vaanam-omni-sign { opacity: 0.55; font-size: 10pt; }\n\
             .vaanam-omni-detail { opacity: 0.45; font-size: 9pt; }\n\
             .vaanam-omni-hint { opacity: 0.40; font-size: 8pt; }\n\
             .vaanam-omni-entry { font-size: 12pt; }\n",
        );
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let ov = Rc::new_cyclic(|weak: &Weak<OmniView>| {
            let mut rows = Vec::with_capacity(MAX_ROWS);
            for i in 0..MAX_ROWS {
                let button = Button::new();
                button.add_css_class("flat");
                button.add_css_class("vaanam-omni-row");
                button.set_hexpand(true);
                button.set_halign(Align::Fill);

                let hbox = GtkBox::new(Orientation::Horizontal, 8);
                let sign = Label::new(None);
                sign.set_size_request(26, -1);
                sign.set_xalign(0.5);
                sign.add_css_class("vaanam-omni-sign");

                let title = Label::new(None);
                title.set_xalign(0.0);
                title.set_hexpand(true);
                title.set_ellipsize(pango::EllipsizeMode::End);

                let detail = Label::new(None);
                detail.set_xalign(1.0);
                detail.set_ellipsize(pango::EllipsizeMode::End);
                detail.add_css_class("vaanam-omni-detail");

                hbox.append(&sign);
                hbox.append(&title);
                hbox.append(&detail);
                button.set_child(Some(&hbox));
                a11y::role(&button, AccessibleRole::ListItem);
                a11y::silent(&sign);

                let weak_c = weak.clone();
                button.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                    if let Some(ov) = weak_c.upgrade() {
                        ov.activate_row(i, false);
                    }
                });
});

                rows.push(RowWidgets {
                    button,
                    sign,
                    title,
                    detail,
                });
            }

            OmniView {
                root,
                entry,
                list,
                hint,
                rows: RefCell::new(rows),
                open: Cell::new(false),
                suppress: Cell::new(false),
                entries: RefCell::new(Rc::new(Vec::new())),
                now: Cell::new(0),
                hits: RefCell::new(Vec::new()),
                answer: RefCell::new(None),
                selected: Cell::new(None),
                accent: RefCell::new("#7fe0c0".to_string()),
                css,
                answerer: RefCell::new(None),
                run_cb: Rc::new(RefCell::new(None)),
                closed_cb: Rc::new(RefCell::new(None)),
                last_search_ms: Cell::new(0.0),
                delay_source: RefCell::new(None),
                weak: RefCell::new(weak.clone()),
                last_said: RefCell::new(String::new()),
                kind_tabs: Cell::new(false),
            }
        });

        // Fill the list with the pre-built rows.
        {
            let rows = ov.rows.borrow();
            for r in rows.iter() {
                ov.list.append(&r.button);
                r.button.set_visible(false);
            }
        }

        // Entry changed -> search.
        {
            let ov_c = ov.clone();
            ov.entry.connect_changed(move |e| {
 crate::crash::guard("changed", || {
                if ov_c.suppress.get() {
                    return;
                }
                let text = e.text().to_string();
                ov_c.on_query_changed(&text);
            });
});
        }

        // Key handling on the entry. Capture phase: GtkEntry handles Return
        // itself (signal "activate") before a bubble-phase controller sees it.
        {
            let ov_c = ov.clone();
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                let alt = mods.contains(gtk4::gdk::ModifierType::ALT_MASK);
                let name = match keyval {
                    gtk4::gdk::Key::Escape => "Esc",
                    gtk4::gdk::Key::Up => "Up",
                    gtk4::gdk::Key::Down => "Down",
                    gtk4::gdk::Key::Page_Up => "PageUp",
                    gtk4::gdk::Key::Page_Down => "PageDown",
                    gtk4::gdk::Key::Return
                    | gtk4::gdk::Key::KP_Enter
                    | gtk4::gdk::Key::ISO_Enter => "Enter",
                    gtk4::gdk::Key::Tab | gtk4::gdk::Key::ISO_Left_Tab => "Tab",
                    _ => return glib::Propagation::Proceed,
                };
                if ov_c.key_alt(name, alt) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }).unwrap_or(glib::Propagation::Proceed));
            ov.entry.add_controller(key_ctl);
        }

        // Safety net: if the entry emits "activate" (Return reached it),
        // run the selected row. Ignore when the bar is already closed.
        {
            let ov_c = ov.clone();
            ov.entry.connect_activate(move |_e| {
 crate::crash::guard("activate", || {
                if !ov_c.is_open() {
                    return;
                }
                ov_c.activate(false);
            });
});
        }

        ov
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn open(&self, entries: Vec<omni::Entry>, now: i64, query: &str) {
        self.open_with(entries, now, query, false);
    }

    pub fn open_tabs(&self, entries: Vec<omni::Entry>, now: i64) {
        self.open_with(entries, now, "", true);
    }

    fn open_with(&self, entries: Vec<omni::Entry>, now: i64, query: &str, tabs: bool) {
        self.cancel_delay();
        *self.entries.borrow_mut() = Rc::new(entries);
        self.now.set(now);
        self.open.set(true);
        self.kind_tabs.set(tabs);

        if tabs {
            self.entry.set_placeholder_text(Some(PLACEHOLDER_TABS));
            a11y::name(&self.entry, NAME_TABS);
            a11y::name(&self.root, NAME_TABS);
            self.hint.set_text(HINT_TABS);
        } else {
            self.entry.set_placeholder_text(Some(PLACEHOLDER_ALL));
            a11y::name(&self.entry, NAME_ALL);
            a11y::name(&self.root, NAME_ALL);
            self.hint.set_text(&hint_all());
        }

        // Size and position against the window.
        if let Some(root) = self.root.root() {
            let w = root.width();
            let h = root.height();
            let width = if w > 0 {
                640.min(w - 40).max(200)
            } else {
                640
            };
            self.root.set_size_request(width, -1);
            let mt = ((h as f64) * 0.12) as i32;
            self.root.set_margin_top(mt.max(12));
        }

        self.suppress.set(true);
        self.entry.set_text(query);
        self.suppress.set(false);

        self.root.set_visible(true);
        self.entry.grab_focus();
        self.last_said.borrow_mut().clear();
        self.run_search(query);
    }

    pub fn close(&self) {
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        self.root.set_visible(false);
        self.cancel_delay();
        if !self.entry.text().is_empty() {
            self.suppress.set(true);
            self.entry.set_text("");
            self.suppress.set(false);
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn set_query(&self, q: &str) {
        self.cancel_delay();
        self.suppress.set(true);
        self.entry.set_text(q);
        self.suppress.set(false);
        self.run_search(q);
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        let css = format!(
            ".vaanam-omni-row {{ padding: 8px 12px; border-radius: 10px; color: #eef2f8; }}\n\
             .vaanam-omni-sel {{ background-image: none; background-color: alpha({0}, 0.17); box-shadow: inset 3px 0 0 {0}; }}\n\
             .vaanam-omni-sign {{ color: alpha({0}, 0.80); font-size: 11pt; }}\n\
             .vaanam-omni-detail {{ color: rgba(226,232,242,0.66); font-size: 9.5pt; }}\n\
             .vaanam-omni-hint {{ color: rgba(226,232,242,0.55); font-size: 9pt; margin-top: 8px; }}\n\
             .vaanam-omni-entry {{ font-size: 14pt; color: #ffffff; caret-color: {0}; }}\n\
             .vaanam-omni-sel .vaanam-omni-sign {{ color: {0}; }}\n",
            hex
        );
        crate::omarchy::style(&self.css, &css);
        self.rebuild_rows();
        self.apply_selection();
    }

    pub fn set_answerer<F: Fn(&str) -> Option<(String, String)> + 'static>(&self, f: F) {
        *self.answerer.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_run<F: Fn(&omni::Entry, bool) + 'static>(&self, f: F) {
        *self.run_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn key(&self, name: &str) -> bool {
        self.key_alt(name, false)
    }

    fn key_alt(&self, name: &str, alt: bool) -> bool {
        match name {
            "Up" => {
                self.move_selection(-1);
                true
            }
            "Down" => {
                self.move_selection(1);
                true
            }
            "PageUp" => {
                self.move_selection(-5);
                true
            }
            "PageDown" => {
                self.move_selection(5);
                true
            }
            "Enter" => {
                self.activate(alt);
                true
            }
            "Esc" => {
                self.close();
                true
            }
            "Tab" => {
                self.tab_complete();
                true
            }
            _ => false,
        }
    }

    pub fn state_line(&self) -> String {
        let entries = self.entries.borrow().clone();
        let hits = self.hits.borrow().clone();
        let answer = self.answer.borrow().clone();
        let mut s = state_line_with_answer(
            self.open.get(),
            &self.entry.text(),
            &hits,
            &entries,
            self.selected.get(),
            answer.as_ref(),
        );
        s.push_str(if self.kind_tabs.get() {
            " kind=tabs"
        } else {
            " kind=all"
        });
        s
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn row_count(&self) -> usize {
        let hits = self.hits.borrow().len();
        let ans = if self.answer.borrow().is_some() { 1 } else { 0 };
        hits + ans
    }

    fn cancel_delay(&self) {
        if let Some(id) = self.delay_source.borrow_mut().take() {
            id.stop();
        }
    }

    fn on_query_changed(&self, text: &str) {
        let slow = self.last_search_ms.get() > SLOW_MS;
        if slow {
            self.cancel_delay();
            let weak = self.weak.borrow().clone();
            let id = crate::timers::timeout_add_local_once(Duration::from_millis(DELAY_MS), move || {
                if let Some(ov) = weak.upgrade() {
                    *ov.delay_source.borrow_mut() = None;
                    let cur = ov.entry.text().to_string();
                    ov.run_search(&cur);
                }
            });
            *self.delay_source.borrow_mut() = Some(id);
        } else {
            self.run_search(text);
        }
    }

    fn run_search(&self, query: &str) {
        let entries = self.entries.borrow().clone();
        let now = self.now.get();
        let t0 = Instant::now();
        let hits = omni::search(&entries, query, now, MAX_ROWS);
        let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
        self.last_search_ms.set(elapsed);
        *self.hits.borrow_mut() = hits;

        let answer = {
            let a = self.answerer.borrow().clone();
            match a {
                Some(f) => f(query),
                None => None,
            }
        };
        *self.answer.borrow_mut() = answer;

        let n = self.row_count();
        self.selected.set(if n > 0 { Some(0) } else { None });
        self.rebuild_rows();
        self.apply_selection();
        self.announce_selection();
    }

    fn rebuild_rows(&self) {
        let hits = self.hits.borrow().clone();
        let answer = self.answer.borrow().clone();
        let entries = self.entries.borrow().clone();
        let accent = self.accent.borrow().clone();
        let rows = self.rows.borrow();
        let mut row_idx = 0usize;

        let total = self.row_count();
        if let Some((title, value)) = &answer {
            if row_idx < rows.len() {
                let r = &rows[row_idx];
                r.sign.set_text(sign_for(omni::What::Answer));
                let esc = glib::markup_escape_text(title);
                r.title.set_markup(esc.as_str());
                r.detail.set_text(value);
                r.button.set_visible(true);
                let detail = format!("answer, {}", value);
                let words = a11y::row_words(title, &detail, row_idx + 1, total);
                a11y::name(&r.button, &words);
                a11y::place(&r.button, row_idx + 1, total);
                row_idx += 1;
            }
        }

        for hit in hits.iter() {
            if row_idx >= rows.len() {
                break;
            }
            let e = match entries.get(hit.entry) {
                Some(e) => e,
                None => continue,
            };
            let r = &rows[row_idx];
            r.sign.set_text(sign_for(e.what));
            let markup = build_markup(&e.title, &hit.marks, &accent);
            r.title.set_markup(&markup);
            r.detail.set_text(&e.detail);
            r.button.set_visible(true);
            let detail = if e.detail.is_empty() {
                kind_word(e.what).to_string()
            } else {
                format!("{}, {}", kind_word(e.what), e.detail)
            };
            let words = a11y::row_words(&e.title, &detail, row_idx + 1, total);
            a11y::name(&r.button, &words);
            a11y::place(&r.button, row_idx + 1, total);
            row_idx += 1;
        }

        for i in row_idx..rows.len() {
            rows[i].button.set_visible(false);
        }
    }

    fn apply_selection(&self) {
        let sel = self.selected.get();
        let rows = self.rows.borrow();
        for (i, r) in rows.iter().enumerate() {
            if Some(i) == sel {
                r.button.add_css_class("vaanam-omni-sel");
                a11y::chosen(&r.button, true);
            } else {
                r.button.remove_css_class("vaanam-omni-sel");
                a11y::chosen(&r.button, false);
            }
        }
    }

    fn announce_selection(&self) {
        if !self.open.get() {
            return;
        }
        let sel = match self.selected.get() {
            Some(i) => i,
            None => {
                let mut last = self.last_said.borrow_mut();
                if last.as_str() != "Nothing found" {
                    *last = "Nothing found".to_string();
                    drop(last);
                    a11y::say(&self.entry, "Nothing found", false);
                }
                return;
            }
        };
        let answer = self.answer.borrow().clone();
        let hits = self.hits.borrow().clone();
        let entries = self.entries.borrow().clone();
        let has_answer = answer.is_some();
        let (title, detail) = if has_answer && sel == 0 {
            match &answer {
                Some((t, v)) => (t.clone(), format!("answer, {}", v)),
                None => return,
            }
        } else {
            let hi = if has_answer { sel - 1 } else { sel };
            match hits.get(hi).and_then(|h| entries.get(h.entry)) {
                Some(e) => {
                    let d = if e.detail.is_empty() {
                        kind_word(e.what).to_string()
                    } else {
                        format!("{}, {}", kind_word(e.what), e.detail)
                    };
                    (e.title.clone(), d)
                }
                None => return,
            }
        };
        let total = self.row_count();
        let words = a11y::row_words(&title, &detail, sel + 1, total);
        {
            let mut last = self.last_said.borrow_mut();
            if last.as_str() == words.as_str() {
                return;
            }
            *last = words.clone();
        }
        a11y::say(&self.entry, &words, false);
    }

    fn move_selection(&self, delta: i32) {
        let n = self.row_count();
        if n == 0 {
            return;
        }
        let cur = self.selected.get();
        let next = step_wrap(cur, delta, n);
        if next == cur {
            return;
        }
        self.selected.set(next);
        self.apply_selection();
        self.announce_selection();
    }

    fn activate(&self, alt: bool) {
        let sel = match self.selected.get() {
            Some(i) => i,
            None => return,
        };
        self.activate_row(sel, alt);
    }

    fn activate_row(&self, row: usize, alt: bool) {
        let answer = self.answer.borrow().clone();
        let hits = self.hits.borrow().clone();
        let entries = self.entries.borrow().clone();
        let has_answer = answer.is_some();
        let entry_opt: Option<omni::Entry> = if has_answer && row == 0 {
            let (title, value) = answer.unwrap();
            Some(omni::Entry {
                what: omni::What::Answer,
                id: answer_value(&title),
                title,
                detail: value,
                t: 0,
                uses: 0,
            })
        } else {
            let hi = if has_answer { row - 1 } else { row };
            hits.get(hi).and_then(|h| entries.get(h.entry).cloned())
        };
        let entry = match entry_opt {
            Some(e) => e,
            None => return,
        };
        let cb = self.run_cb.borrow().clone();
        // Close before the callback so it can hand the focus to the terminal.
        self.close();
        if let Some(f) = cb {
            f(&entry, alt);
        }
    }

    fn tab_complete(&self) {
        let sel = match self.selected.get() {
            Some(i) => i,
            None => return,
        };
        let answer = self.answer.borrow().clone();
        let hits = self.hits.borrow().clone();
        let entries = self.entries.borrow().clone();
        let has_answer = answer.is_some();
        let title: Option<String> = if has_answer && sel == 0 {
            answer.map(|(t, _)| t)
        } else {
            let hi = if has_answer { sel - 1 } else { sel };
            hits.get(hi)
                .and_then(|h| entries.get(h.entry))
                .map(|e| e.title.clone())
        };
        if let Some(t) = title {
            self.cancel_delay();
            self.suppress.set(true);
            self.entry.set_text(&t);
            self.suppress.set(false);
            self.run_search(&t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(what: omni::What, id: &str, title: &str, detail: &str) -> omni::Entry {
        omni::Entry {
            what,
            id: id.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            t: 0,
            uses: 0,
        }
    }

    #[test]
    fn test_sign_for_all_kinds() {
        assert_eq!(sign_for(omni::What::Action), "\u{2318}");
        assert_eq!(sign_for(omni::What::Command), "$");
        assert_eq!(sign_for(omni::What::Host), "@");
        assert_eq!(sign_for(omni::What::Folder), "~");
        assert_eq!(sign_for(omni::What::Sky), "\u{2726}");
        assert_eq!(sign_for(omni::What::Snippet), "#");
        assert_eq!(sign_for(omni::What::Tab), "\u{25ad}");
        assert_eq!(sign_for(omni::What::Answer), "=");
    }

    #[test]
    fn test_build_markup_plain() {
        let m = build_markup("git status", &[], "#7fe0c0");
        assert_eq!(m, "git status");
    }

    #[test]
    fn test_build_markup_marks() {
        let m = build_markup("git status", &[(0, 3)], "#7fe0c0");
        assert_eq!(m, "<span foreground=\"#7fe0c0\">git</span> status");
    }

    #[test]
    fn test_build_markup_escapes() {
        let m = build_markup("a<b&c", &[(0, 1)], "#7fe0c0");
        assert_eq!(
            m,
            "<span foreground=\"#7fe0c0\">a</span>&lt;b&amp;c"
        );
    }

    #[test]
    fn test_build_markup_utf8_borders() {
        // "é" is two bytes; a mark that starts in the middle must be clamped.
        let s = "caf\u{00e9}";
        let m = build_markup(s, &[(3, 4)], "#7fe0c0");
        // byte 3 is the first byte of é (c=0, a=1, f=2, é=3..5)
        assert_eq!(m, "caf<span foreground=\"#7fe0c0\">\u{00e9}</span>");
        let m2 = build_markup(s, &[(4, 5)], "#7fe0c0");
        // byte 4 is inside é; clamp start back to 3
        assert_eq!(m2, "caf<span foreground=\"#7fe0c0\">\u{00e9}</span>");
    }

    #[test]
    fn test_build_markup_overlap_merged() {
        let m = build_markup("abcdef", &[(0, 2), (1, 4)], "#7fe0c0");
        assert_eq!(m, "<span foreground=\"#7fe0c0\">abcd</span>ef");
    }

    #[test]
    fn test_step_wrap_down() {
        assert_eq!(step_wrap(Some(0), 1, 3), Some(1));
        assert_eq!(step_wrap(Some(2), 1, 3), Some(0));
    }

    #[test]
    fn test_step_wrap_up() {
        assert_eq!(step_wrap(Some(0), -1, 3), Some(2));
        assert_eq!(step_wrap(Some(1), -1, 3), Some(0));
    }

    #[test]
    fn test_step_wrap_empty() {
        assert_eq!(step_wrap(None, 1, 0), None);
        assert_eq!(step_wrap(Some(0), 1, 0), None);
    }

    #[test]
    fn test_step_wrap_from_none() {
        assert_eq!(step_wrap(None, 1, 3), Some(0));
        assert_eq!(step_wrap(None, -1, 3), Some(2));
    }

    #[test]
    fn test_answer_value_strips_one_equals() {
        assert_eq!(answer_value("= 144"), "144");
        assert_eq!(answer_value("= -3.5 km"), "-3.5 km");
        assert_eq!(answer_value("= a = b"), "a = b");
        assert_eq!(answer_value("144"), "144");
    }

    #[test]
    fn test_state_line() {
        let entries = vec![
            e(omni::What::Command, "git status", "git status", ""),
            e(omni::What::Action, "new-tab", "New tab", ""),
        ];
        let hits = vec![
            omni::Hit {
                entry: 0,
                score: 1.0,
                marks: vec![],
            },
            omni::Hit {
                entry: 1,
                score: 0.5,
                marks: vec![],
            },
        ];
        let s = state_line(true, "gi", &hits, &entries, Some(0));
        assert_eq!(
            s,
            "OMNI open=true q=\"gi\" rows=2 sel=0 [Command:git status|Action:New tab]"
        );
    }

    #[test]
    fn test_state_line_none_selected() {
        let entries = vec![e(omni::What::Command, "ls", "ls", "")];
        let hits = vec![omni::Hit {
            entry: 0,
            score: 1.0,
            marks: vec![],
        }];
        let s = state_line(false, "", &hits, &entries, None);
        assert_eq!(s, "OMNI open=false q=\"\" rows=1 sel=-1 [Command:ls]");
    }

    #[test]
    fn test_state_line_with_answer_first() {
        let entries = vec![e(omni::What::Command, "ls", "ls", "")];
        let hits = vec![omni::Hit {
            entry: 0,
            score: 1.0,
            marks: vec![],
        }];
        let ans = ("= 144".to_string(), "\u{21a9} copy".to_string());
        let s = state_line_with_answer(true, "12*12", &hits, &entries, Some(0), Some(&ans));
        assert_eq!(
            s,
            "OMNI open=true q=\"12*12\" rows=2 sel=0 [Answer:= 144|Command:ls]"
        );
    }

    #[test]
    fn test_state_line_with_answer_only() {
        let entries: Vec<omni::Entry> = Vec::new();
        let hits: Vec<omni::Hit> = Vec::new();
        let ans = ("= 144".to_string(), "\u{21a9} copy".to_string());
        let s = state_line_with_answer(true, "12*12", &hits, &entries, Some(0), Some(&ans));
        assert_eq!(
            s,
            "OMNI open=true q=\"12*12\" rows=1 sel=0 [Answer:= 144]"
        );
    }

    #[test]
    fn test_state_line_first_five() {
        let entries: Vec<omni::Entry> = (0..7)
            .map(|i| e(omni::What::Command, &format!("c{}", i), &format!("c{}", i), ""))
            .collect();
        let hits: Vec<omni::Hit> = (0..7)
            .map(|i| omni::Hit {
                entry: i,
                score: 1.0,
                marks: vec![],
            })
            .collect();
        let s = state_line(true, "c", &hits, &entries, Some(0));
        assert!(s.contains("Command:c0|Command:c1|Command:c2|Command:c3|Command:c4"));
        assert!(!s.contains("c5"));
    }
}
