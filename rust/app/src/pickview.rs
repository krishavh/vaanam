//! Pick view: a searchable list with a live preview (GTK 4).
//!
//! Used for text colours and profiles. The view is a small card at the right
//! side of the window (or centred) with a search field, fixed row buttons and
//! a hint line. `filter` and `window_of` are pure and tested.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, AccessibleRole, Align, Box as GtkBox, Button, Entry, Label, Orientation};

use crate::a11y;

const MAX_ROWS: usize = 12;
const PAGE_STEP: i32 = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub colours: Vec<[u8; 3]>,
    pub mark: bool,
}

/// All words of `query` (lower case) must be in title+detail+id (lower case).
/// The order stays; a title that starts with the query comes first.
pub fn filter(rows: &[Row], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..rows.len()).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut first: Vec<usize> = Vec::new();
    let mut rest: Vec<usize> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let hay = format!("{} {} {}", row.title, row.detail, row.id).to_lowercase();
        let ok = words.iter().all(|w| hay.contains(w));
        if !ok {
            continue;
        }
        if row.title.to_lowercase().starts_with(&q) {
            first.push(i);
        } else {
            rest.push(i);
        }
    }
    first.extend(rest);
    first
}

/// New first row so that `sel` is visible in a window of `shown` rows.
pub fn window_of(sel: usize, len: usize, shown: usize, top: usize) -> usize {
    if len == 0 || shown == 0 {
        return 0;
    }
    let sel = sel.min(len - 1);
    let max_top = len.saturating_sub(shown);
    let mut t = top.min(max_top);
    if sel < t {
        t = sel;
    } else if sel >= t.saturating_add(shown) {
        t = sel.saturating_add(1).saturating_sub(shown);
    }
    t.min(max_top)
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Pango markup for a colour sample: ` Aa ` in the text colour on the ground,
/// then one bullet for each of the six colours, all on the same ground.
/// Empty input gives an empty string.
pub fn sample_markup(colours: &[[u8; 3]]) -> String {
    if colours.len() < 2 {
        return String::new();
    }
    let ground = match colours.get(0) {
        Some(c) => hex(*c),
        None => return String::new(),
    };
    let text = match colours.get(1) {
        Some(c) => hex(*c),
        None => return String::new(),
    };
    let mut out = String::new();
    out.push_str("<span background=\"");
    out.push_str(&ground);
    out.push_str("\" foreground=\"");
    out.push_str(&text);
    out.push_str("\"> Aa </span>");
    for c in colours.iter().skip(2).take(6) {
        out.push_str("<span background=\"");
        out.push_str(&ground);
        out.push_str("\" foreground=\"");
        out.push_str(&hex(*c));
        out.push_str("\">\u{25cf}</span>");
    }
    out
}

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

fn state_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}

type RowCb = Rc<dyn Fn(&Row)>;
type CancelCb = Rc<dyn Fn()>;

struct RowWidgets {
    button: Button,
    sample: Label,
    title: Label,
    detail: Label,
    mark: Label,
}

pub struct PickView {
    root: GtkBox,
    entry: Entry,
    list: GtkBox,
    rows: RefCell<Vec<RowWidgets>>,
    open: Cell<bool>,
    suppress: Cell<bool>,
    all_rows: RefCell<Rc<Vec<Row>>>,
    visible: RefCell<Vec<usize>>,
    selected: Cell<Option<usize>>,
    top: Cell<usize>,
    last_id: RefCell<Option<String>>,
    css: gtk4::CssProvider,
    move_cb: RefCell<Option<RowCb>>,
    take_cb: RefCell<Option<RowCb>>,
    cancel_cb: RefCell<Option<CancelCb>>,
    last_said: RefCell<String>,
}

impl PickView {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 6);
        root.add_css_class("vaanam-keys");
        root.add_css_class("vaanam-pick");
        root.set_halign(Align::Center);
        root.set_valign(Align::Center);
        root.set_margin_top(24);
        root.set_margin_bottom(24);
        root.set_margin_start(24);
        root.set_margin_end(24);
        root.set_size_request(430, -1);
        root.set_hexpand(false);
        root.set_visible(false);
        a11y::part(&root, AccessibleRole::Dialog, "Choose");

        let entry = Entry::new();
        entry.set_has_frame(false);
        entry.set_hexpand(true);
        entry.add_css_class("vaanam-pick-entry");
        a11y::name(&entry, "Search colours");
        root.append(&entry);

        let list = GtkBox::new(Orientation::Vertical, 2);
        list.set_hexpand(true);
        a11y::role(&list, AccessibleRole::List);
        a11y::name(&list, "Colours");
        root.append(&list);

        let hint = Label::new(Some("\u{23ce} take \u{00b7} \u{2191} \u{2193} look \u{00b7} esc back"));
        hint.add_css_class("vaanam-pick-hint");
        hint.set_xalign(0.0);
        hint.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&hint);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(
            &css,
            ".vaanam-keys.vaanam-pick { box-shadow: 0 18px 60px rgba(0,0,0,0.60); background-color: rgba(18,20,26,0.96); border-radius: 14px; padding: 12px; }\n\
             .vaanam-pick-row { padding: 6px 10px; border-radius: 9px; }\n\
             .vaanam-pick-sel { background-color: rgba(255,255,255,0.08); }\n\
             .vaanam-pick-sample { font-size: 10pt; }\n\
             .vaanam-pick-detail { opacity: 0.60; font-size: 9pt; }\n\
             .vaanam-pick-mark { opacity: 0.90; font-size: 10pt; }\n\
             .vaanam-pick-hint { opacity: 0.40; font-size: 8pt; }\n\
             .vaanam-pick-entry { font-size: 12pt; }\n",
        );
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let ov = Rc::new_cyclic(|weak: &Weak<PickView>| {
            let mut rows = Vec::with_capacity(MAX_ROWS);
            for i in 0..MAX_ROWS {
                let button = Button::new();
                button.add_css_class("flat");
                button.add_css_class("vaanam-pick-row");
                button.set_hexpand(true);
                button.set_halign(Align::Fill);

                let hbox = GtkBox::new(Orientation::Horizontal, 8);

                let sample = Label::new(None);
                sample.set_xalign(0.0);
                sample.add_css_class("vaanam-pick-sample");

                let title = Label::new(None);
                title.set_xalign(0.0);
                title.set_hexpand(true);
                title.set_max_width_chars(24);
                title.set_width_chars(1);
                title.set_ellipsize(pango::EllipsizeMode::End);

                let detail = Label::new(None);
                detail.set_xalign(1.0);
                detail.set_max_width_chars(20);
                detail.set_width_chars(1);
                detail.set_ellipsize(pango::EllipsizeMode::End);
                detail.add_css_class("vaanam-pick-detail");

                let mark = Label::new(None);
                mark.set_xalign(1.0);
                mark.add_css_class("vaanam-pick-mark");

                hbox.append(&sample);
                hbox.append(&title);
                hbox.append(&detail);
                hbox.append(&mark);
                button.set_child(Some(&hbox));
                a11y::role(&button, AccessibleRole::ListItem);
                a11y::silent(&sample);
                a11y::silent(&mark);

                let weak_c = weak.clone();
                button.connect_clicked(move |_| {
                    crate::crash::guard("pick_clicked", || {
                        if let Some(ov) = weak_c.upgrade() {
                            ov.click_row(i);
                        }
                    });
                });

                rows.push(RowWidgets {
                    button,
                    sample,
                    title,
                    detail,
                    mark,
                });
            }

            PickView {
                root,
                entry,
                list,
                rows: RefCell::new(rows),
                open: Cell::new(false),
                suppress: Cell::new(false),
                all_rows: RefCell::new(Rc::new(Vec::new())),
                visible: RefCell::new(Vec::new()),
                selected: Cell::new(None),
                top: Cell::new(0),
                last_id: RefCell::new(None),
                css,
                move_cb: RefCell::new(None),
                take_cb: RefCell::new(None),
                cancel_cb: RefCell::new(None),
                last_said: RefCell::new(String::new()),
            }
        });

        {
            let rows = ov.rows.borrow();
            for r in rows.iter() {
                ov.list.append(&r.button);
                r.button.set_visible(false);
            }
        }

        {
            let ov_c = ov.clone();
            ov.entry.connect_changed(move |e| {
                crate::crash::guard("pick_changed", || {
                    if ov_c.suppress.get() {
                        return;
                    }
                    let text = e.text().to_string();
                    ov_c.on_query_changed(&text);
                });
            });
        }

        {
            let ov_c = ov.clone();
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, _mods| {
                crate::crash::guard("pick_key_pressed", || {
                    let name = match keyval {
                        gtk4::gdk::Key::Escape => "Esc",
                        gtk4::gdk::Key::Up => "Up",
                        gtk4::gdk::Key::Down => "Down",
                        gtk4::gdk::Key::Page_Up => "PageUp",
                        gtk4::gdk::Key::Page_Down => "PageDown",
                        gtk4::gdk::Key::Home => "Home",
                        gtk4::gdk::Key::End => "End",
                        gtk4::gdk::Key::Return
                        | gtk4::gdk::Key::KP_Enter
                        | gtk4::gdk::Key::ISO_Enter => "Enter",
                        _ => return glib::Propagation::Proceed,
                    };
                    if ov_c.key(name) {
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                })
                .unwrap_or(glib::Propagation::Proceed)
            });
            ov.entry.add_controller(key_ctl);
        }

        {
            let ov_c = ov.clone();
            ov.entry.connect_activate(move |_e| {
                crate::crash::guard("pick_activate", || {
                    if !ov_c.is_open() {
                        return;
                    }
                    ov_c.take_selected();
                });
            });
        }

        {
            let ov_c = ov.clone();
            let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
            scroll.connect_scroll(move |_c, _dx, dy| {
                crate::crash::guard("pick_scroll", || {
                    if !ov_c.is_open() {
                        return glib::Propagation::Proceed;
                    }
                    if dy > 0.0 {
                        ov_c.move_selection(1);
                    } else if dy < 0.0 {
                        ov_c.move_selection(-1);
                    }
                    glib::Propagation::Stop
                })
                .unwrap_or(glib::Propagation::Proceed)
            });
            ov.list.add_controller(scroll);
        }

        ov
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn open(&self, hint: &str, rows: Vec<Row>, small: bool) {
        self.entry.set_placeholder_text(Some(hint));
        if small {
            self.root.set_halign(Align::End);
            a11y::name(&self.root, hint);
            a11y::name(&self.entry, "Search colours");
            a11y::name(&self.list, "Colours");
        } else {
            self.root.set_halign(Align::Center);
            a11y::name(&self.root, hint);
            a11y::name(&self.entry, "Search profiles");
            a11y::name(&self.list, "Profiles");
        }
        self.root.set_valign(Align::Center);
        self.root.set_size_request(430, -1);
        self.last_said.borrow_mut().clear();

        *self.all_rows.borrow_mut() = Rc::new(rows);
        let visible = filter(&self.all_rows.borrow(), "");
        *self.visible.borrow_mut() = visible;

        let marked = {
            let all = self.all_rows.borrow().clone();
            all.iter().position(|r| r.mark)
        };
        let sel = match marked {
            Some(i) => Some(i),
            None => {
                if self.visible.borrow().is_empty() {
                    None
                } else {
                    Some(0)
                }
            }
        };
        self.selected.set(sel);
        let n = self.visible.borrow().len();
        let top = match sel {
            Some(i) => window_of(i, n, MAX_ROWS, 0),
            None => 0,
        };
        self.top.set(top);
        *self.last_id.borrow_mut() = self.selected_row().map(|r| r.id);

        self.open.set(true);
        self.suppress.set(true);
        self.entry.set_text("");
        self.suppress.set(false);

        self.root.set_visible(true);
        self.rebuild_rows();
        self.apply_selection();
        self.announce_selection();
        self.entry.grab_focus();
    }

    pub fn close(&self) {
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        self.root.set_visible(false);
    }

    pub fn set_accent(&self, hex: &str) {
        let css = format!(
            ".vaanam-keys.vaanam-pick {{ box-shadow: 0 18px 60px rgba(0,0,0,0.60); background-color: rgba(18,20,26,0.96); border-radius: 14px; padding: 12px; }}\n\
             .vaanam-pick-row {{ padding: 6px 10px; border-radius: 9px; color: #eef2f8; }}\n\
             .vaanam-pick-sel {{ background-image: none; background-color: alpha({0}, 0.17); box-shadow: inset 3px 0 0 {0}; }}\n\
             .vaanam-pick-sample {{ font-size: 10pt; }}\n\
             .vaanam-pick-detail {{ color: rgba(226,232,242,0.66); font-size: 9pt; }}\n\
             .vaanam-pick-mark {{ color: {0}; font-size: 10pt; }}\n\
             .vaanam-pick-hint {{ color: rgba(226,232,242,0.55); font-size: 8pt; margin-top: 8px; }}\n\
             .vaanam-pick-entry {{ font-size: 12pt; color: #ffffff; caret-color: {0}; }}\n",
            hex
        );
        crate::omarchy::style(&self.css, &css);
        self.rebuild_rows();
        self.apply_selection();
    }

    pub fn connect_move<F: Fn(&Row) + 'static>(&self, f: F) {
        *self.move_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_take<F: Fn(&Row) + 'static>(&self, f: F) {
        *self.take_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_cancel<F: Fn() + 'static>(&self, f: F) {
        *self.cancel_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn key(&self, name: &str) -> bool {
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
                self.move_selection(-PAGE_STEP);
                true
            }
            "PageDown" => {
                self.move_selection(PAGE_STEP);
                true
            }
            "Home" => {
                self.select_index(Some(0), true);
                true
            }
            "End" => {
                let n = self.visible.borrow().len();
                if n > 0 {
                    self.select_index(Some(n - 1), true);
                }
                true
            }
            "Enter" => {
                self.take_selected();
                true
            }
            "Esc" => {
                self.cancel();
                true
            }
            _ => false,
        }
    }

    pub fn set_query(&self, q: &str) {
        self.suppress.set(true);
        self.entry.set_text(q);
        self.suppress.set(false);
        self.on_query_changed(q);
    }

    pub fn state_line(&self) -> String {
        if !self.open.get() {
            return "PICK open=false".to_string();
        }
        let rows = self.visible.borrow().len();
        let (sel, title) = match self.selected_row() {
            Some(r) => {
                let id = if r.id.is_empty() {
                    "-".to_string()
                } else {
                    r.id.clone()
                };
                (id, r.title.clone())
            }
            None => ("-".to_string(), String::new()),
        };
        let text = self.entry.text().to_string();
        format!(
            "PICK open=true rows={} sel={} title=\"{}\" text=\"{}\"",
            rows,
            sel,
            state_escape(&title),
            state_escape(&text)
        )
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn selected_row(&self) -> Option<Row> {
        let sel = self.selected.get()?;
        let row_idx = {
            let vis = self.visible.borrow();
            *vis.get(sel)?
        };
        let all = self.all_rows.borrow().clone();
        all.get(row_idx).cloned()
    }

    fn row_at_visible(&self, vis_idx: usize) -> Option<Row> {
        let row_idx = {
            let vis = self.visible.borrow();
            *vis.get(vis_idx)?
        };
        let all = self.all_rows.borrow().clone();
        all.get(row_idx).cloned()
    }

    fn on_query_changed(&self, text: &str) {
        let all = self.all_rows.borrow().clone();
        let vis = filter(&all, text);
        *self.visible.borrow_mut() = vis;
        let n = self.visible.borrow().len();
        let new_sel = if n > 0 { Some(0) } else { None };
        self.select_index(new_sel, true);
    }

    fn select_index(&self, new_sel: Option<usize>, notify: bool) {
        let old_id = self.last_id.borrow().clone();
        let n = self.visible.borrow().len();
        let sel = match new_sel {
            Some(i) if i < n => Some(i),
            _ => None,
        };
        self.selected.set(sel);
        let top = match sel {
            Some(i) => window_of(i, n, MAX_ROWS, self.top.get()),
            None => 0,
        };
        self.top.set(top);
        self.rebuild_rows();
        self.apply_selection();
        self.announce_selection();

        if !notify {
            return;
        }
        let new_row = self.selected_row();
        let new_id = new_row.as_ref().map(|r| r.id.clone());
        *self.last_id.borrow_mut() = new_id.clone();
        if new_id == old_id {
            return;
        }
        if let Some(row) = new_row {
            let cb = self.move_cb.borrow().clone();
            if let Some(f) = cb {
                f(&row);
            }
        }
    }

    fn move_selection(&self, delta: i32) {
        let n = self.visible.borrow().len();
        if n == 0 {
            return;
        }
        let cur = self.selected.get();
        let next = step_wrap(cur, delta, n);
        if next == cur {
            return;
        }
        self.select_index(next, true);
    }

    fn take_selected(&self) {
        let sel = match self.selected.get() {
            Some(i) => i,
            None => return,
        };
        let row = match self.row_at_visible(sel) {
            Some(r) => r,
            None => return,
        };
        self.close();
        let cb = self.take_cb.borrow().clone();
        if let Some(f) = cb {
            f(&row);
        }
    }

    fn click_row(&self, button_idx: usize) {
        let vis_idx = self.top.get().saturating_add(button_idx);
        let row = match self.row_at_visible(vis_idx) {
            Some(r) => r,
            None => return,
        };
        self.close();
        let cb = self.take_cb.borrow().clone();
        if let Some(f) = cb {
            f(&row);
        }
    }

    fn cancel(&self) {
        self.close();
        let cb = self.cancel_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    fn rebuild_rows(&self) {
        let all = self.all_rows.borrow().clone();
        let vis = self.visible.borrow().clone();
        let top = self.top.get();
        let rows = self.rows.borrow();
        let mut shown = 0usize;

        let total = vis.len();
        for (i, r) in rows.iter().enumerate() {
            let vis_idx = top.saturating_add(i);
            let row = vis.get(vis_idx).and_then(|idx| all.get(*idx));
            match row {
                Some(row) => {
                    let markup = sample_markup(&row.colours);
                    if markup.is_empty() {
                        r.sample.set_text("");
                    } else {
                        r.sample.set_markup(&markup);
                    }
                    r.title.set_text(&row.title);
                    r.detail.set_text(&row.detail);
                    if row.mark {
                        r.mark.set_text("\u{2713}");
                    } else {
                        r.mark.set_text("");
                    }
                    r.button.set_visible(true);
                    let detail = if row.mark {
                        if row.detail.is_empty() {
                            "in use".to_string()
                        } else {
                            format!("{}, in use", row.detail)
                        }
                    } else {
                        row.detail.clone()
                    };
                    let words = a11y::row_words(&row.title, &detail, vis_idx + 1, total);
                    a11y::name(&r.button, &words);
                    a11y::place(&r.button, vis_idx + 1, total);
                    shown += 1;
                }
                None => {
                    r.button.set_visible(false);
                }
            }
        }
        let _ = shown;
    }

    fn apply_selection(&self) {
        let sel = self.selected.get();
        let top = self.top.get();
        let rows = self.rows.borrow();
        for (i, r) in rows.iter().enumerate() {
            let vis_idx = top.saturating_add(i);
            if Some(vis_idx) == sel {
                r.button.add_css_class("vaanam-pick-sel");
                a11y::chosen(&r.button, true);
            } else {
                r.button.remove_css_class("vaanam-pick-sel");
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
        let row = match self.selected_row() {
            Some(r) => r,
            None => return,
        };
        let total = self.visible.borrow().len();
        let detail = if row.mark {
            if row.detail.is_empty() {
                "in use".to_string()
            } else {
                format!("{}, in use", row.detail)
            }
        } else {
            row.detail.clone()
        };
        let words = a11y::row_words(&row.title, &detail, sel + 1, total);
        {
            let mut last = self.last_said.borrow_mut();
            if last.as_str() == words.as_str() {
                return;
            }
            *last = words.clone();
        }
        a11y::say(&self.entry, &words, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, title: &str, detail: &str) -> Row {
        Row {
            id: id.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            colours: Vec::new(),
            mark: false,
        }
    }

    #[test]
    fn test_filter_empty_query_keeps_order() {
        let rows = vec![row("a", "Alpha", ""), row("b", "Beta", "")];
        assert_eq!(filter(&rows, ""), vec![0, 1]);
    }

    #[test]
    fn test_filter_all_words() {
        let rows = vec![
            row("nord", "Nord", "dark blue"),
            row("solar", "Solar", "dark warm"),
            row("light", "Light", "bright"),
        ];
        assert_eq!(filter(&rows, "dark"), vec![0, 1]);
        assert_eq!(filter(&rows, "dark blue"), vec![0]);
        assert_eq!(filter(&rows, "dark warm"), vec![1]);
    }

    #[test]
    fn test_filter_prefix_first() {
        let rows = vec![
            row("x", "Old Nord", ""),
            row("nord", "Nord", ""),
            row("y", "Nordic", ""),
        ];
        assert_eq!(filter(&rows, "nord"), vec![1, 2, 0]);
    }

    #[test]
    fn test_filter_case_insensitive() {
        let rows = vec![row("nord", "Nord", "Dark")];
        assert_eq!(filter(&rows, "NORD"), vec![0]);
        assert_eq!(filter(&rows, "dark"), vec![0]);
    }

    #[test]
    fn test_window_of_keeps_visible() {
        assert_eq!(window_of(0, 20, 12, 0), 0);
        assert_eq!(window_of(11, 20, 12, 0), 0);
        assert_eq!(window_of(12, 20, 12, 0), 1);
        assert_eq!(window_of(19, 20, 12, 0), 8);
        assert_eq!(window_of(5, 20, 12, 10), 5);
        assert_eq!(window_of(15, 20, 12, 0), 4);
    }

    #[test]
    fn test_window_of_short_list() {
        assert_eq!(window_of(0, 3, 12, 0), 0);
        assert_eq!(window_of(2, 3, 12, 5), 0);
        assert_eq!(window_of(0, 0, 12, 0), 0);
        assert_eq!(window_of(0, 3, 0, 0), 0);
    }

    #[test]
    fn test_sample_markup_empty() {
        assert_eq!(sample_markup(&[]), "");
        assert_eq!(sample_markup(&[[1, 2, 3]]), "");
    }

    #[test]
    fn test_sample_markup_colours() {
        let m = sample_markup(&[
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
        ]);
        assert!(m.contains("background=\"#000000\""));
        assert!(m.contains("foreground=\"#ffffff\""));
        assert!(m.contains("> Aa </span>"));
        assert!(m.contains("foreground=\"#ff0000\""));
        assert!(m.contains("foreground=\"#00ff00\""));
        assert!(m.contains("\u{25cf}"));
    }

    #[test]
    fn test_sample_markup_six_bullets() {
        let m = sample_markup(&[
            [0, 0, 0],
            [255, 255, 255],
            [1, 1, 1],
            [2, 2, 2],
            [3, 3, 3],
            [4, 4, 4],
            [5, 5, 5],
            [6, 6, 6],
        ]);
        assert_eq!(m.matches('\u{25cf}').count(), 6);
    }
}
