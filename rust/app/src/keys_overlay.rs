// Port of vaanam/shortcuts.py: the shortcuts overlay, GTK 4 widgets.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, AccessibleRole, Align, Box as GtkBox, Button, Entry, Label, Orientation, PolicyType, ScrolledWindow};

use crate::a11y;
use crate::keymap;

type RunCb = Rc<RefCell<Option<Rc<dyn Fn(&str) -> bool>>>>;
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

fn step_index(cur: Option<usize>, delta: i32, can_run: &[bool]) -> Option<usize> {
    let n = can_run.len();
    if n == 0 {
        return None;
    }
    if delta == 0 {
        return match cur {
            Some(i) if i < n && can_run[i] => Some(i),
            _ => can_run.iter().position(|&b| b),
        };
    }
    let step: isize = if delta > 0 { 1 } else { -1 };
    let mut idx: isize = match cur {
        Some(i) if i < n => i as isize,
        _ => {
            if step > 0 {
                -1
            } else {
                n as isize
            }
        }
    };
    loop {
        idx += step;
        if idx < 0 || idx >= n as isize {
            return None;
        }
        if can_run[idx as usize] {
            return Some(idx as usize);
        }
    }
}

fn row_words_for(sc: &keymap::Shortcut, pos: usize, total: usize) -> String {
    let mac = keymap::is_mac();
    let keys_text = keymap::keys_for(&sc.id, mac);
    let keys = if keys_text.is_empty() {
        "no key".to_string()
    } else {
        keys_text
    };
    a11y::row_words(&sc.label, &keys, pos, total)
}

fn columns_for(width: i32) -> usize {
    if width >= 1000 {
        3
    } else if width >= 660 {
        2
    } else {
        1
    }
}

pub struct KeysOverlay {
    root: GtkBox,
    entry: Entry,
    columns: GtkBox,
    scroll: ScrolledWindow,
    open: RefCell<bool>,
    supported: fn(&str) -> bool,
    accent: RefCell<String>,
    css: gtk4::CssProvider,
    run_cb: RunCb,
    closed_cb: ClosedCb,
    visible_ids: Rc<RefCell<Vec<String>>>,
    row_widgets: RefCell<Vec<gtk4::Widget>>,
    row_can_run: RefCell<Vec<bool>>,
    selected: RefCell<Option<usize>>,
    learned: RefCell<std::collections::HashSet<String>>,
    progress_label: Label,
    weak_self: Weak<KeysOverlay>,
    last_width: Cell<i32>,
    last_said: RefCell<String>,
}

impl KeysOverlay {
    pub fn new(supported: fn(&str) -> bool) -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("vaanam-keys");
        root.set_size_request(860, -1);
        a11y::part(&root, AccessibleRole::Dialog, "Keyboard shortcuts");

        let header = GtkBox::new(Orientation::Horizontal, 10);
        let entry = Entry::new();
        a11y::name(&entry, "Search shortcuts");
        entry.set_placeholder_text(Some(
            "Keyboard shortcuts  \u{00b7}  type to filter: split, tab, copy\u{2026}",
        ));
        entry.set_hexpand(true);
        entry.set_has_frame(false);
        let hint = Label::new(Some("Esc closes"));
        hint.add_css_class("vaanam-keys-hint");
        hint.set_valign(Align::Center);
        header.append(&entry);
        header.append(&hint);
        root.append(&header);

        let scroll = ScrolledWindow::new();
        scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        scroll.set_max_content_height(520);
        scroll.set_propagate_natural_height(true);
        scroll.set_vexpand(true);

        let columns = GtkBox::new(Orientation::Horizontal, 26);
        columns.set_valign(Align::Start);
        a11y::role(&columns, AccessibleRole::List);
        a11y::name(&columns, "Shortcuts");
        scroll.set_child(Some(&columns));
        root.append(&scroll);

        let progress_label = Label::new(Some("USE A KEY 3 TIMES AND IT IS YOURS"));
        progress_label.add_css_class("vaanam-keys-progress");
        progress_label.set_xalign(0.0);
        progress_label.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&progress_label);

        let hint = Label::new(Some(
            "type to search  \u{00b7}  \u{2191} \u{2193} to choose  \u{00b7}  \u{23ce} to run  \u{00b7}  esc to close",
        ));
        hint.add_css_class("vaanam-keys-hint");
        hint.set_opacity(0.60);
        hint.set_xalign(0.0);
        hint.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&hint);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css,
            ".vaanam-keys-sel { background-color: alpha(currentColor, 0.10); border-left: 2px solid #7fe0c0; }\n.vaanam-keys-progress { font-size: 8pt; letter-spacing: 1.5px; opacity: 0.55; }",
        );
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let ov = Rc::new_cyclic(|weak| KeysOverlay {
            root,
            entry: entry.clone(),
            columns,
            scroll,
            open: RefCell::new(false),
            supported,
            accent: RefCell::new("#7fe0c0".to_string()),
            css,
            run_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
            visible_ids: Rc::new(RefCell::new(Vec::new())),
            row_widgets: RefCell::new(Vec::new()),
            row_can_run: RefCell::new(Vec::new()),
            selected: RefCell::new(None),
            learned: RefCell::new(std::collections::HashSet::new()),
            progress_label,
            weak_self: weak.clone(),
            last_width: Cell::new(0),
            last_said: RefCell::new(String::new()),
        });

        {
            let ov_c = ov.clone();
            entry.connect_changed(move |e| {
 crate::crash::guard("changed", || {
                let text = e.text().to_string();
                ov_c.rebuild(&text);
            });
});
        }

        {
            let ov_c = ov.clone();
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                if keyval == gtk4::gdk::Key::Escape {
                    ov_c.close();
                    return glib::Propagation::Stop;
                }
                if keyval == gtk4::gdk::Key::Down || (mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK) && keyval == gtk4::gdk::Key::n) {
                    ov_c.move_selection(1);
                    return glib::Propagation::Stop;
                }
                if keyval == gtk4::gdk::Key::Up || (mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK) && keyval == gtk4::gdk::Key::p) {
                    ov_c.move_selection(-1);
                    return glib::Propagation::Stop;
                }
                if keyval == gtk4::gdk::Key::Return
                    || keyval == gtk4::gdk::Key::KP_Enter
                    || keyval == gtk4::gdk::Key::ISO_Enter
                {
                    ov_c.activate_selected();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            entry.add_controller(key_ctl);
        }

        {
            let ov_c = ov.clone();
            entry.connect_activate(move |_e| {
 crate::crash::guard("activate", || {
                if !ov_c.is_open() {
                    return;
                }
                ov_c.activate_selected();
            });
});
        }

        ov.rebuild("");
        ov
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        let css = format!(
            ".vaanam-keys-sel {{ background-color: alpha(currentColor, 0.10); border-left: 2px solid {}; }}\n.vaanam-keys-progress {{ font-size: 8pt; letter-spacing: 1.5px; opacity: 0.55; }}",
            hex
        );
        crate::omarchy::style(&self.css, &css);
        let text = self.entry.text().to_string();
        self.rebuild(&text);
    }

    pub fn set_learned(&self, ids: &[String]) {
        {
            let mut set = self.learned.borrow_mut();
            set.clear();
            for id in ids {
                set.insert(id.clone());
            }
        }
        self.update_progress();
        let text = self.entry.text().to_string();
        self.rebuild(&text);
    }

    pub fn learned_count(&self) -> usize {
        let mac = keymap::is_mac();
        let all = keymap::search("", mac, &|_| true);
        let learned = self.learned.borrow();
        all.iter().filter(|sc| learned.contains(&sc.id)).count()
    }

    fn update_progress(&self) {
        let mac = keymap::is_mac();
        let all = keymap::search("", mac, &|_| true);
        let total = all.len();
        let learned = self.learned.borrow();
        let known = all.iter().filter(|sc| learned.contains(&sc.id)).count();
        let text = if known == 0 {
            "USE A KEY 3 TIMES AND IT IS YOURS".to_string()
        } else {
            format!("YOU KNOW {} OF {}", known, total)
        };
        self.progress_label.set_text(&text);
    }

    pub fn open(&self, window_width: i32, window_height: i32) {
        *self.open.borrow_mut() = true;
        self.last_said.borrow_mut().clear();
        self.apply_size(window_width, window_height);
        self.root.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn close(&self) {
        if !*self.open.borrow() {
            return;
        }
        *self.open.borrow_mut() = false;
        self.root.set_visible(false);
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn toggle(&self, window_width: i32, window_height: i32) {
        if self.is_open() {
            self.close();
        } else {
            self.open(window_width, window_height);
        }
    }

    pub fn set_filter(&self, text: &str) {
        self.entry.set_text(text);
    }

    pub fn visible_ids(&self) -> Vec<String> {
        self.visible_ids.borrow().clone()
    }

    pub fn selected_id(&self) -> Option<String> {
        let sel = *self.selected.borrow();
        let ids = self.visible_ids.borrow();
        sel.and_then(|i| ids.get(i).cloned())
    }

    pub fn move_selection(&self, delta: i32) {
        let can_run = self.row_can_run.borrow().clone();
        let cur = *self.selected.borrow();
        let next = step_index(cur, delta, &can_run);
        if next == cur {
            return;
        }
        *self.selected.borrow_mut() = next;
        self.apply_selection();
        self.announce_selection();
    }

    pub fn activate_selected(&self) -> bool {
        let sel = *self.selected.borrow();
        let id = match sel {
            Some(i) => self.visible_ids.borrow().get(i).cloned(),
            None => None,
        };
        match id {
            Some(id) => self.activate_id(&id),
            None => false,
        }
    }

    fn activate_id(&self, id: &str) -> bool {
        let cb = self.run_cb.borrow().clone();
        match cb {
            Some(f) => {
                self.close();
                f(id)
            }
            None => false,
        }
    }

    pub fn connect_run<F: Fn(&str) -> bool + 'static>(&self, f: F) {
        *self.run_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    fn apply_size(&self, w: i32, h: i32) {
        let _ = h;
        let n = columns_for(w);
        let width = match n {
            3 => 1120.min(w - 100),
            2 => 800.min(w - 60),
            _ => 520.min(w - 30),
        };
        let width = width.max(200);
        self.root.set_size_request(width, -1);
        self.columns.set_size_request(width, -1);
        let text = self.entry.text().to_string();
        self.rebuild_with_n(&text, n);
    }

    fn rebuild(&self, query: &str) {
        let w = self.root.width();
        let w = if w > 0 {
            self.last_width.set(w);
            w
        } else {
            self.last_width.get()
        };
        let n = columns_for(w);
        self.rebuild_with_n(query, n);
    }

    fn rebuild_with_n(&self, query: &str, n: usize) {
        while let Some(child) = self.columns.first_child() {
            self.columns.remove(&child);
        }
        self.visible_ids.borrow_mut().clear();
        self.row_widgets.borrow_mut().clear();
        self.row_can_run.borrow_mut().clear();
        *self.selected.borrow_mut() = None;

        let mac = keymap::is_mac();
        let rows = keymap::search(query, mac, &|_| true);

        if rows.is_empty() {
            let lbl = Label::new(Some("No shortcut matches."));
            lbl.add_css_class("vaanam-keys-hint");
            lbl.set_halign(Align::Center);
            lbl.set_valign(Align::Center);
            lbl.set_margin_top(24);
            lbl.set_margin_bottom(24);
            self.columns.append(&lbl);
            return;
        }

        let total = rows.len();
        let mut by_group: Vec<(String, Vec<&'static keymap::Shortcut>)> = Vec::new();
        for sc in rows {
            if let Some(pos) = by_group.iter().position(|(g, _)| g == &sc.group) {
                by_group[pos].1.push(sc);
            } else {
                by_group.push((sc.group.clone(), vec![sc]));
            }
        }

        let sizes: Vec<usize> = by_group.iter().map(|(_, v)| v.len()).collect();
        let layout = keymap::layout_columns(&sizes, n);

        let accent = self.accent.borrow().clone();
        let mut pos = 0usize;
        for col_indices in layout {
            let col = GtkBox::new(Orientation::Vertical, 2);
            col.set_size_request(240, -1);
            col.set_hexpand(true);
            for idx in col_indices {
                if let Some((group, scs)) = by_group.get(idx) {
                    let title = Label::new(None);
                    title.set_markup(&format!(
                        "<span foreground=\"{}\">{}</span>",
                        accent,
                        group.to_uppercase()
                    ));
                    title.add_css_class("vaanam-keys-group");
                    title.set_xalign(0.0);
                    a11y::role(&title, AccessibleRole::Heading);
                    col.append(&title);
                    for sc in scs {
                        pos += 1;
                        let (row, can_run) = self.make_row(sc, pos, total);
                        self.visible_ids.borrow_mut().push(sc.id.clone());
                        self.row_widgets.borrow_mut().push(row.clone());
                        self.row_can_run.borrow_mut().push(can_run);
                        col.append(&row);
                    }
                }
            }
            self.columns.append(&col);
        }

        let can_run = self.row_can_run.borrow().clone();
        let first = step_index(None, 1, &can_run);
        *self.selected.borrow_mut() = first;
        self.apply_selection();
        self.announce_selection();
    }

    fn apply_selection(&self) {
        let selected = *self.selected.borrow();
        let widgets = self.row_widgets.borrow();
        for (i, w) in widgets.iter().enumerate() {
            if Some(i) == selected {
                w.add_css_class("vaanam-keys-sel");
                a11y::chosen(w, true);
            } else {
                w.remove_css_class("vaanam-keys-sel");
                a11y::chosen(w, false);
            }
        }
        if let Some(i) = selected {
            if let Some(w) = widgets.get(i) {
                self.scroll_to_row(w);
            }
        }
    }

    fn announce_selection(&self) {
        if !*self.open.borrow() {
            return;
        }
        let sel = *self.selected.borrow();
        let ids = self.visible_ids.borrow().clone();
        let total = ids.len();
        let id = match sel.and_then(|i| ids.get(i).cloned()) {
            Some(id) => id,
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
        let sc = match keymap::get(&id) {
            Some(sc) => sc,
            None => return,
        };
        let pos = sel.unwrap_or(0) + 1;
        let words = row_words_for(sc, pos, total);
        {
            let mut last = self.last_said.borrow_mut();
            if last.as_str() == words.as_str() {
                return;
            }
            *last = words.clone();
        }
        a11y::say(&self.entry, &words, false);
    }

    fn scroll_to_row(&self, row: &gtk4::Widget) {
        let adj = self.scroll.vadjustment();
        let bounds = match row.compute_bounds(&self.columns) {
            Some(b) => b,
            None => return,
        };
        let top = bounds.y() as f64;
        let bottom = top + bounds.height() as f64;
        let page = adj.page_size();
        let value = adj.value();
        if top < value {
            adj.set_value(top);
        } else if bottom > value + page {
            adj.set_value(bottom - page);
        }
    }

    fn make_row(&self, sc: &'static keymap::Shortcut, pos: usize, total: usize) -> (gtk4::Widget, bool) {
        let supported = (self.supported)(&sc.id);
        let special = matches!(
            sc.id.as_str(),
            "ghost-accept" | "ghost-word" | "ghost-hide" | "goto-tab"
        );
        let runnable = supported && !special;
        let content = GtkBox::new(Orientation::Horizontal, 0);
        content.set_hexpand(true);

        let label = Label::new(None);
        if self.learned.borrow().contains(&sc.id) {
            let accent = self.accent.borrow().clone();
            let escaped = glib::markup_escape_text(&sc.label);
            label.set_markup(&format!(
                "{} <span foreground=\"{}\" alpha=\"60%\">\u{2713}</span>",
                escaped, accent
            ));
        } else {
            label.set_text(&sc.label);
        }
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(pango::EllipsizeMode::End);
        content.append(&label);

        let mac = keymap::is_mac();
        let keys_text = keymap::keys_for(&sc.id, mac);
        let caps = keymap::caps(&keys_text, mac);
        if caps.is_empty() {
            let text = if sc.id == "plain-english" {
                "just type"
            } else {
                "no key"
            };
            let orlbl = Label::new(Some(text));
            orlbl.add_css_class("vaanam-keys-or");
            orlbl.set_valign(Align::Center);
            content.append(&orlbl);
        } else {
            for (i, alt) in caps.iter().take(2).enumerate() {
                if i > 0 {
                    let orlbl = Label::new(Some("or"));
                    orlbl.add_css_class("vaanam-keys-or");
                    orlbl.set_valign(Align::Center);
                    content.append(&orlbl);
                }
                for token in alt {
                    let cap = Label::new(Some(token));
                    cap.add_css_class("vaanam-keycap");
                    cap.set_valign(Align::Center);
                    content.append(&cap);
                }
            }
        }

        if !supported {
            let soon = Label::new(Some("soon"));
            soon.add_css_class("vaanam-keys-soon");
            soon.set_valign(Align::Center);
            content.append(&soon);
        }

        let words = row_words_for(sc, pos, total);

        if runnable {
            let btn = Button::new();
            btn.add_css_class("flat");
            btn.add_css_class("vaanam-keys-row");
            btn.set_hexpand(true);
            btn.set_valign(Align::Center);
            btn.set_child(Some(&content));
            a11y::role(&btn, AccessibleRole::ListItem);
            a11y::name(&btn, &words);
            a11y::place(&btn, pos, total);
            if !sc.note.is_empty() {
                btn.set_tooltip_text(Some(&sc.note));
            }
            let id = sc.id.clone();
            let weak = self.weak_self.clone();
            btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(ov) = weak.upgrade() {
                    ov.activate_id(&id);
                }
            });
});
            (btn.upcast(), true)
        } else {
            let bx = GtkBox::new(Orientation::Horizontal, 0);
            bx.add_css_class("vaanam-keys-row");
            bx.set_hexpand(true);
            bx.set_valign(Align::Center);
            bx.append(&content);
            a11y::role(&bx, AccessibleRole::ListItem);
            a11y::name(&bx, &words);
            a11y::place(&bx, pos, total);
            if !sc.note.is_empty() {
                bx.set_tooltip_text(Some(&sc.note));
            }
            if !supported {
                bx.set_opacity(0.45);
            }
            (bx.upcast(), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_down_from_none() {
        assert_eq!(step_index(None, 1, &[false, true, true]), Some(1));
    }

    #[test]
    fn step_up_from_none() {
        assert_eq!(step_index(None, -1, &[true, true, false]), Some(1));
    }

    #[test]
    fn step_no_wrap() {
        assert_eq!(step_index(Some(2), 1, &[true, true, true]), None);
        assert_eq!(step_index(Some(0), -1, &[true, true, true]), None);
    }

    #[test]
    fn step_skips_unrunnable() {
        assert_eq!(step_index(Some(0), 1, &[true, false, true]), Some(2));
        assert_eq!(step_index(Some(2), -1, &[true, false, true]), Some(0));
    }

    #[test]
    fn step_zero_keeps_valid() {
        assert_eq!(step_index(Some(1), 0, &[true, true]), Some(1));
        assert_eq!(step_index(Some(1), 0, &[true, false]), Some(0));
    }

    #[test]
    fn columns_for_limits() {
        assert_eq!(columns_for(1000), 3);
        assert_eq!(columns_for(999), 2);
        assert_eq!(columns_for(660), 2);
        assert_eq!(columns_for(659), 1);
        assert_eq!(columns_for(0), 1);
        assert_eq!(columns_for(-5), 1);
    }
}
