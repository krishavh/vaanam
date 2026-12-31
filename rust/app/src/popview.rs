//! Two small views at the terminal text: completion list and letter labels (GTK 4).
//!
//! PopList: a small list of completion candidates placed at the cursor. Keys come
//! from the window; the terminal keeps the keyboard focus.
//! GrabLayer: a veil over the terminal with boxes around pickable text and
//! letter labels. It is shown for a second only.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, AccessibleRole, Align, Box as GtkBox, CssProvider, DrawingArea, Fixed, Label, Orientation, Overlay, Revealer, RevealerTransitionType};

use crate::a11y;
use crate::complete::{Cand, List, What};
use crate::grab::{Hit, Typed};

const MAX_ROWS: usize = 9;
const ROW_HEIGHT: i32 = 26;
const POP_MIN_W: i32 = 260;
const POP_MAX_W: i32 = 560;
const POP_PAD: i32 = 5;
const FOOTER_H: i32 = 14;

const GRAB_HINT: &str = "type the letters: copy  \u{00b7}  with Shift: put on the line  \u{00b7}  Esc";

fn hex_to_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r, g, b))
}

fn css_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn sign_and_color(what: What) -> (&'static str, &'static str) {
    match what {
        What::Command => ("\u{276f}", "#7aa2f7"),
        What::Sub => ("\u{203a}", "#9ece6a"),
        What::Flag => ("\u{2013}", "#e0af68"),
        What::Folder => ("\u{25b8}", "#7dcfff"),
        What::File => ("\u{00b7}", "#a9b1d6"),
        What::Branch => ("\u{2442}", "#bb9af7"),
        What::Tag => ("\u{25c7}", "#f7768e"),
        What::Host => ("@", "#ff9e64"),
        What::Target => ("\u{25ce}", "#2ac3de"),
        What::Script => ("\u{25b7}", "#b4f9f8"),
        What::Var => ("$", "#c0caf5"),
        What::History => ("\u{21ba}", "#565f89"),
    }
}

fn markup_with_marks(text: &str, marks: &[(usize, usize)], accent: &str) -> String {
    if marks.is_empty() {
        return glib::markup_escape_text(text).to_string();
    }
    let mut ranges: Vec<(usize, usize)> = marks
        .iter()
        .filter_map(|&(a, b)| {
            if a < b && b <= text.len() {
                Some((a, b))
            } else {
                None
            }
        })
        .collect();
    ranges.sort_by_key(|r| r.0);
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for r in ranges {
        if let Some(last) = merged.last_mut() {
            if r.0 <= last.1 {
                last.1 = last.1.max(r.1);
                continue;
            }
        }
        merged.push(r);
    }
    let mut out = String::new();
    let mut pos = 0usize;
    for (a, b) in merged {
        if a > pos {
            out.push_str(&glib::markup_escape_text(&text[pos..a]));
        }
        if b > a {
            out.push_str(&format!(
                "<span foreground=\"{}\" weight=\"bold\">{}</span>",
                accent,
                glib::markup_escape_text(&text[a..b])
            ));
        }
        pos = b;
    }
    if pos < text.len() {
        out.push_str(&glib::markup_escape_text(&text[pos..]));
    }
    out
}

fn adjust_offset(selected: usize, offset: usize, total: usize, max_rows: usize) -> usize {
    if total == 0 || max_rows == 0 {
        return 0;
    }
    let selected = selected.min(total - 1);
    let mut start = offset.min(total.saturating_sub(max_rows));
    if selected < start {
        start = selected;
    } else if selected >= start + max_rows {
        start = selected - max_rows + 1;
    }
    start.min(total.saturating_sub(max_rows))
}

fn visible_count(offset: usize, total: usize, max_rows: usize) -> usize {
    total.saturating_sub(offset).min(max_rows)
}

fn footer_text(selected: usize, total: usize, max_rows: usize) -> Option<String> {
    if total > max_rows {
        Some(format!("{} of {}", selected + 1, total))
    } else {
        None
    }
}

fn place_popup(x: f64, y: f64, ch: f64, w: i32, h: i32, list_w: i32, list_h: i32) -> (i32, i32) {
    let mut px = x.round() as i32;
    let max_x = (w - list_w).max(0);
    px = px.clamp(0, max_x);
    let below = y + ch;
    let above = y - list_h as f64;
    let py = if below + list_h as f64 <= h as f64 {
        below.round() as i32
    } else if above >= 0.0 {
        above.round() as i32
    } else {
        (h - list_h).max(0)
    };
    (px, py)
}

fn grab_box_rect(hit: &Hit, cw: f64, ch: f64, left: f64, top: f64) -> (f64, f64, f64, f64) {
    let x = left + hit.col as f64 * cw;
    let y = top + hit.row as f64 * ch;
    let w = hit.cells as f64 * cw;
    let h = ch;
    (x, y, w, h)
}

fn rounded_rect(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

struct RowWidgets {
    row: GtkBox,
    sign: Label,
    text: Label,
    detail: Label,
}

pub struct PopList {
    root: GtkBox,
    revealer: Revealer,
    content: GtkBox,
    footer: Label,
    rows: RefCell<Vec<RowWidgets>>,
    items: RefCell<Vec<Cand>>,
    selected: Cell<usize>,
    offset: Cell<usize>,
    total: Cell<usize>,
    replace: Cell<usize>,
    open: Cell<bool>,
    take_cb: RefCell<Option<Rc<dyn Fn(&Cand)>>>,
    accent: RefCell<String>,
    font: RefCell<String>,
    font_px: Cell<f64>,
    provider: CssProvider,
    last_said: RefCell<String>,
}

impl PopList {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 0);
        root.set_halign(Align::Start);
        root.set_valign(Align::Start);
        root.set_can_target(false);
        root.set_can_focus(false);
        a11y::part(&root, AccessibleRole::Group, "Completions");

        let revealer = Revealer::new();
        revealer.set_transition_type(RevealerTransitionType::Crossfade);
        revealer.set_transition_duration(80);
        revealer.set_reveal_child(false);
        revealer.set_can_target(false);

        let content = GtkBox::new(Orientation::Vertical, 0);
        content.add_css_class("poplist-content");
        content.set_can_target(false);
        a11y::role(&content, AccessibleRole::List);
        a11y::name(&content, "Completions");

        let mut rows = Vec::new();
        for _ in 0..MAX_ROWS {
            let row = GtkBox::new(Orientation::Horizontal, 6);
            row.add_css_class("poplist-row");
            row.set_can_target(true);
            row.set_can_focus(false);
            row.set_visible(false);

            let sign = Label::new(None);
            sign.add_css_class("poplist-sign");
            sign.set_size_request(16, 16);
            sign.set_halign(Align::Center);
            sign.set_valign(Align::Center);
            sign.set_can_target(false);

            let text = Label::new(None);
            text.add_css_class("poplist-text");
            text.set_ellipsize(pango::EllipsizeMode::End);
            text.set_hexpand(true);
            text.set_halign(Align::Start);
            text.set_xalign(0.0);
            text.set_can_target(false);

            let detail = Label::new(None);
            detail.add_css_class("poplist-detail");
            detail.set_ellipsize(pango::EllipsizeMode::End);
            detail.set_halign(Align::End);
            detail.set_xalign(1.0);
            detail.set_opacity(0.5);
            detail.set_can_target(false);

            row.append(&sign);
            row.append(&text);
            row.append(&detail);
            content.append(&row);
            a11y::role(&row, AccessibleRole::ListItem);
            a11y::silent(&sign);
            rows.push(RowWidgets { row, sign, text, detail });
        }

        let footer = Label::new(None);
        footer.add_css_class("poplist-footer");
        footer.set_halign(Align::Start);
        footer.set_visible(false);
        content.append(&footer);

        revealer.set_child(Some(&content));
        root.append(&revealer);

        let provider = CssProvider::new();
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let rc = Rc::new(Self {
            root,
            revealer,
            content,
            footer,
            rows: RefCell::new(rows),
            items: RefCell::new(Vec::new()),
            selected: Cell::new(0),
            offset: Cell::new(0),
            total: Cell::new(0),
            replace: Cell::new(0),
            open: Cell::new(false),
            take_cb: RefCell::new(None),
            accent: RefCell::new("#7aa2f7".to_string()),
            font: RefCell::new("monospace".to_string()),
            font_px: Cell::new(13.0),
            provider,
            last_said: RefCell::new(String::new()),
        });
        rc.attach_gestures();
        rc.apply_css();
        rc
    }

    fn attach_gestures(self: &Rc<Self>) {
        let rows = self.rows.borrow();
        for (idx, rw) in rows.iter().enumerate() {
            let gesture = gtk4::GestureClick::new();
            let weak = Rc::downgrade(self);
            gesture.connect_released(move |_, _, _, _| {
 crate::crash::guard("released", || {
                if let Some(pop) = weak.upgrade() {
                    pop.click_row(idx);
                }
            });
});
            rw.row.add_controller(gesture);
        }
    }

    fn click_row(&self, idx: usize) {
        if !self.open.get() {
            return;
        }
        let offset = self.offset.get();
        let i = offset + idx;
        let cand = {
            let items = self.items.borrow();
            items.get(i).cloned()
        };
        if let Some(c) = cand {
            let cb = self.take_cb.borrow().clone();
            if let Some(f) = cb {
                f(&c);
            }
        }
    }

    fn apply_css(&self) {
        let accent = self.accent.borrow().clone();
        let (r, g, b) = hex_to_rgb(&accent).unwrap_or((122, 162, 247));
        let font = self.font.borrow().clone();
        let font = if font.is_empty() { "monospace".to_string() } else { font };
        let font_px = self.font_px.get();
        let css = format!(
            ".poplist-content {{\n\
                background-image: none; background-color: rgba(10, 13, 23, 0.94);\n\
                border: 1px solid rgba(255, 255, 255, 0.12);\n\
                border-radius: 12px;\n\
                padding: {}px;\n\
                box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);\n\
            }}\n\
            .poplist-row {{\n\
                padding: 2px 6px;\n\
                border-radius: 8px;\n\
                min-height: {}px;\n\
            }}\n\
            .poplist-row.selected {{\n\
                background-image: none; background-color: rgba({}, {}, {}, 0.18);\n\
            }}\n\
            .poplist-sign {{\n\
                font-size: 11px;\n\
                font-weight: bold;\n\
            }}\n\
            .poplist-text {{\n\
                font-family: \"{}\";\n\
                font-size: {:.1}px/*cell*/;\n\
            }}\n\
            .poplist-detail {{\n\
                font-size: 11px;\n\
                opacity: 0.5;\n\
            }}\n\
            .poplist-footer {{\n\
                font-size: 10px;\n\
                color: #9a9a9a;\n\
                padding-top: 2px;\n\
            }}\n",
            POP_PAD,
            ROW_HEIGHT,
            r,
            g,
            b,
            css_escape(&font),
            font_px
        );
        crate::omarchy::style(&self.provider, &css);
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn show(&self, list: &List, x: f64, y: f64, ch: f64, w: i32, h: i32) {
        *self.items.borrow_mut() = list.items.clone();
        self.replace.set(list.replace);
        self.total.set(list.items.len());
        self.selected.set(0);
        self.offset.set(0);
        self.open.set(true);
        self.last_said.borrow_mut().clear();
        self.render();
        self.announce_selection();
        let visible = visible_count(0, list.items.len(), MAX_ROWS);
        let footer_h = if list.items.len() > MAX_ROWS { FOOTER_H } else { 0 };
        let list_h = visible as i32 * ROW_HEIGHT + POP_PAD * 2 + footer_h;
        let (_, nat_w, _, _) = self.content.measure(Orientation::Horizontal, -1);
        let list_w = nat_w.clamp(POP_MIN_W, POP_MAX_W);
        self.content.set_size_request(list_w, -1);
        let (px, py) = place_popup(x, y, ch, w, h, list_w, list_h);
        self.root.set_margin_start(px);
        self.root.set_margin_top(py);
        self.revealer.set_reveal_child(true);
    }

    pub fn hide(&self) {
        self.open.set(false);
        self.revealer.set_reveal_child(false);
        self.items.borrow_mut().clear();
        self.total.set(0);
        self.selected.set(0);
        self.offset.set(0);
        self.replace.set(0);
        self.render();
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn step(&self, by: i32) {
        if !self.open.get() {
            return;
        }
        let total = self.total.get();
        if total == 0 {
            return;
        }
        let cur = self.selected.get() as i32;
        let next = (cur + by).rem_euclid(total as i32) as usize;
        self.selected.set(next);
        let off = adjust_offset(next, self.offset.get(), total, MAX_ROWS);
        self.offset.set(off);
        self.render();
        self.announce_selection();
    }

    pub fn current(&self) -> Option<Cand> {
        if !self.open.get() {
            return None;
        }
        let items = self.items.borrow();
        items.get(self.selected.get()).cloned()
    }

    pub fn connect_take<F: Fn(&Cand) + 'static>(&self, f: F) {
        *self.take_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn set_colors(&self, accent: &str, font: &str, font_px: f64) {
        *self.accent.borrow_mut() = accent.to_string();
        *self.font.borrow_mut() = font.to_string();
        self.font_px.set(font_px);
        self.apply_css();
        if self.open.get() {
            self.render();
        }
    }

    fn render(&self) {
        let total = self.total.get();
        let selected = self.selected.get();
        let offset = self.offset.get();
        let visible = visible_count(offset, total, MAX_ROWS);
        let accent = self.accent.borrow().clone();
        let clones: Vec<Cand> = {
            let items = self.items.borrow();
            let end = (offset + visible).min(items.len());
            if offset < end {
                items[offset..end].to_vec()
            } else {
                Vec::new()
            }
        };
        let rows = self.rows.borrow();
        for (idx, rw) in rows.iter().enumerate() {
            if idx < clones.len() {
                let cand = &clones[idx];
                let (sign, color) = sign_and_color(cand.what);
                let sign_markup = format!(
                    "<span foreground=\"{}\">{}</span>",
                    color,
                    glib::markup_escape_text(sign)
                );
                rw.sign.set_markup(&sign_markup);
                let text_markup = markup_with_marks(&cand.text, &cand.marks, &accent);
                rw.text.set_markup(&text_markup);
                rw.detail.set_text(&cand.detail);
                let pos = offset + idx + 1;
                let words = a11y::row_words(&cand.text, &cand.detail, pos, total);
                a11y::name(&rw.row, &words);
                a11y::place(&rw.row, pos, total);
                if offset + idx == selected {
                    rw.row.add_css_class("selected");
                    a11y::chosen(&rw.row, true);
                } else {
                    rw.row.remove_css_class("selected");
                    a11y::chosen(&rw.row, false);
                }
                rw.row.set_visible(true);
            } else {
                rw.row.remove_css_class("selected");
                a11y::chosen(&rw.row, false);
                rw.row.set_visible(false);
            }
        }
        if let Some(ft) = footer_text(selected, total, MAX_ROWS) {
            self.footer.set_text(&ft);
            self.footer.set_visible(true);
        } else {
            self.footer.set_visible(false);
        }
    }

    pub fn state_line(&self) -> String {
        let open = self.open.get();
        let total = self.total.get();
        let sel = self.selected.get();
        let replace = self.replace.get();
        let (text, what) = if open {
            let items = self.items.borrow();
            if let Some(c) = items.get(sel) {
                (c.text.clone(), format!("{:?}", c.what))
            } else {
                (String::new(), "None".to_string())
            }
        } else {
            (String::new(), "None".to_string())
        };
        let text = text.replace('"', "\\\"");
        format!(
            "POP open={} n={} sel={} text=\"{}\" what={} replace={}",
            open, total, sel, text, what, replace
        )
    }

    fn announce_selection(&self) {
        if !self.open.get() {
            return;
        }
        let total = self.total.get();
        let sel = self.selected.get();
        let cand = {
            let items = self.items.borrow();
            items.get(sel).cloned()
        };
        let cand = match cand {
            Some(c) => c,
            None => {
                let mut last = self.last_said.borrow_mut();
                if last.as_str() != "Nothing found" {
                    *last = "Nothing found".to_string();
                    drop(last);
                    a11y::say(&self.root, "Nothing found", false);
                }
                return;
            }
        };
        let words = a11y::row_words(&cand.text, &cand.detail, sel + 1, total);
        {
            let mut last = self.last_said.borrow_mut();
            if last.as_str() == words.as_str() {
                return;
            }
            *last = words.clone();
        }
        a11y::say(&self.root, &words, false);
    }
}

pub struct GrabLayer {
    root: Overlay,
    area: DrawingArea,
    fixed: Fixed,
    hint: Label,
    hits: RefCell<Vec<Hit>>,
    labels: RefCell<Vec<String>>,
    typed: RefCell<String>,
    cw: Cell<f64>,
    ch: Cell<f64>,
    left: Cell<f64>,
    top: Cell<f64>,
    accent: RefCell<String>,
    open: Cell<bool>,
    provider: CssProvider,
    label_widgets: RefCell<Vec<Label>>,
}

impl GrabLayer {
    pub fn new() -> Rc<Self> {
        let root = Overlay::new();
        root.set_halign(Align::Fill);
        root.set_valign(Align::Fill);
        root.set_can_target(false);
        root.set_can_focus(false);
        a11y::part(&root, AccessibleRole::Group, "Letters for texts on the screen");

        let area = DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_halign(Align::Fill);
        area.set_valign(Align::Fill);
        area.set_can_target(false);
        area.set_can_focus(false);

        let fixed = Fixed::new();
        fixed.set_halign(Align::Fill);
        fixed.set_valign(Align::Fill);
        fixed.set_can_target(false);
        fixed.set_can_focus(false);

        let hint = Label::new(Some(GRAB_HINT));
        hint.add_css_class("grab-hint");
        hint.set_halign(Align::Center);
        hint.set_valign(Align::End);
        hint.set_margin_bottom(12);
        hint.set_can_target(false);
        hint.set_can_focus(false);
        hint.set_visible(false);

        root.add_overlay(&area);
        root.add_overlay(&fixed);
        root.add_overlay(&hint);

        let provider = CssProvider::new();
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let rc = Rc::new(Self {
            root,
            area,
            fixed,
            hint,
            hits: RefCell::new(Vec::new()),
            labels: RefCell::new(Vec::new()),
            typed: RefCell::new(String::new()),
            cw: Cell::new(8.0),
            ch: Cell::new(16.0),
            left: Cell::new(0.0),
            top: Cell::new(0.0),
            accent: RefCell::new("#7aa2f7".to_string()),
            open: Cell::new(false),
            provider,
            label_widgets: RefCell::new(Vec::new()),
        });
        rc.apply_css();
        rc.install_draw();
        rc
    }

    fn apply_css(&self) {
        let accent = self.accent.borrow().clone();
        let (r, g, b) = hex_to_rgb(&accent).unwrap_or((122, 162, 247));
        let css = format!(
            ".grab-label {{\n\
                background-image: none; background-color: rgb({}, {}, {});\n\
                color: #0b0f18;\n\
                font-weight: bold;\n\
                font-size: 11px;\n\
                padding: 0 4px;\n\
                border-radius: 4px;\n\
                min-height: 16px;\n\
            }}\n\
            .grab-hint {{\n\
                background-image: none; background-color: rgba(10, 13, 23, 0.90);\n\
                color: #e6e6e6;\n\
                font-size: 12px;\n\
                padding: 4px 10px;\n\
                border-radius: 12px;\n\
                border: 1px solid rgba(255, 255, 255, 0.12);\n\
            }}\n",
            r, g, b
        );
        crate::omarchy::style(&self.provider, &css);
    }

    fn install_draw(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.area.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
            if let Some(layer) = weak.upgrade() {
                layer.draw(cr, w, h);
            }
        });
});
    }

    fn draw(&self, cr: &gtk4::cairo::Context, w: i32, h: i32) {
        let _ = (w, h);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.38);
        cr.paint().ok();
        let accent = self.accent.borrow().clone();
        let (r, g, b) = hex_to_rgb(&accent).unwrap_or((122, 162, 247));
        let cw = self.cw.get();
        let ch = self.ch.get();
        let left = self.left.get();
        let top = self.top.get();
        let hits = self.hits.borrow();
        for hit in hits.iter() {
            let (x, y, bw, bh) = grab_box_rect(hit, cw, ch, left, top);
            rounded_rect(cr, x, y, bw, bh, 4.0);
            cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.10);
            cr.fill_preserve().ok();
            cr.set_source_rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 0.50);
            cr.set_line_width(1.0);
            cr.stroke().ok();
        }
    }

    pub fn widget(&self) -> &Overlay {
        &self.root
    }

    pub fn show(&self, hits: Vec<Hit>, labels: Vec<String>, cw: f64, ch: f64, left: f64, top: f64) {
        *self.hits.borrow_mut() = hits;
        *self.labels.borrow_mut() = labels;
        self.typed.borrow_mut().clear();
        self.cw.set(cw);
        self.ch.set(ch);
        self.left.set(left);
        self.top.set(top);
        self.open.set(true);
        self.hint.set_visible(true);
        self.update_labels();
        self.area.queue_draw();
        let n = self.hits.borrow().len();
        let msg = format!("{} texts have letters. Type a letter to copy it.", n);
        a11y::say(&self.root, &msg, false);
    }

    pub fn hide(&self) {
        self.open.set(false);
        self.hint.set_visible(false);
        self.hits.borrow_mut().clear();
        self.labels.borrow_mut().clear();
        self.typed.borrow_mut().clear();
        for l in self.label_widgets.borrow().iter() {
            l.set_visible(false);
        }
        self.area.queue_draw();
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    fn update_labels(&self) {
        let hits = self.hits.borrow();
        let labels = self.labels.borrow();
        let typed = self.typed.borrow().clone();
        let cw = self.cw.get();
        let ch = self.ch.get();
        let left = self.left.get();
        let top = self.top.get();
        let mut widgets = self.label_widgets.borrow_mut();
        while widgets.len() < hits.len() {
            let l = Label::new(None);
            l.add_css_class("grab-label");
            l.set_can_target(false);
            l.set_can_focus(false);
            l.set_visible(false);
            self.fixed.put(&l, 0.0, 0.0);
            widgets.push(l);
        }
        for (i, hit) in hits.iter().enumerate() {
            let lab = labels.get(i).cloned().unwrap_or_default();
            let matches = typed.is_empty() || lab.starts_with(&typed);
            let l = &widgets[i];
            if !matches {
                l.set_visible(false);
                continue;
            }
            let display = lab.to_uppercase();
            l.set_text(&display);
            a11y::silent(l);
            // A hidden label has no size: show it before the measure.
            l.set_visible(true);
            let (x, y, _, _) = grab_box_rect(hit, cw, ch, left, top);
            let (_, nat_w, _, _) = l.measure(Orientation::Horizontal, -1);
            let (_, nat_h, _, _) = l.measure(Orientation::Vertical, -1);
            let lx = (x - nat_w as f64 - 2.0).max(0.0);
            let ly = y + (ch - nat_h as f64) / 2.0;
            self.fixed.move_(l, lx, ly);
        }
        for i in hits.len()..widgets.len() {
            widgets[i].set_visible(false);
        }
    }

    pub fn letter(&self, c: char) -> Typed {
        if !self.open.get() {
            return Typed::None;
        }
        let mut typed = self.typed.borrow_mut();
        typed.push(c.to_ascii_lowercase());
        let t = typed.clone();
        drop(typed);
        let labels = self.labels.borrow().clone();
        let res = crate::grab::step(&labels, &t);
        match &res {
            Typed::None => {
                self.typed.borrow_mut().pop();
            }
            Typed::Done(_) => {}
            Typed::Keep(_) => {}
        }
        self.update_labels();
        res
    }

    pub fn back(&self) -> bool {
        let mut typed = self.typed.borrow_mut();
        if typed.pop().is_some() {
            drop(typed);
            self.update_labels();
            true
        } else {
            false
        }
    }

    pub fn hit(&self, i: usize) -> Option<Hit> {
        self.hits.borrow().get(i).cloned()
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        self.apply_css();
        self.area.queue_draw();
    }

    pub fn state_line(&self) -> String {
        let open = self.open.get();
        let hits = self.hits.borrow();
        let labels = self.labels.borrow();
        let typed = self.typed.borrow().clone();
        let n = hits.len();
        let first = hits.first().map(|h| h.text.clone()).unwrap_or_default();
        let label = labels.first().cloned().unwrap_or_default();
        format!(
            "GRAB open={} n={} typed=\"{}\" first=\"{}\" label=\"{}\"",
            open, n, typed, first, label
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_to_rgb() {
        assert_eq!(hex_to_rgb("#7aa2f7"), Some((122, 162, 247)));
        assert_eq!(hex_to_rgb("7aa2f7"), Some((122, 162, 247)));
        assert_eq!(hex_to_rgb("#xyz"), None);
    }

    #[test]
    fn test_sign_and_color_all() {
        let kinds = [
            What::Command, What::Sub, What::Flag, What::Folder, What::File,
            What::Branch, What::Tag, What::Host, What::Target, What::Script,
            What::Var, What::History,
        ];
        for k in kinds {
            let (s, c) = sign_and_color(k);
            assert!(!s.is_empty());
            assert!(c.starts_with('#'));
        }
    }

    #[test]
    fn test_markup_no_marks() {
        let m = markup_with_marks("a<b", &[], "#fff");
        assert_eq!(m, "a&lt;b");
    }

    #[test]
    fn test_markup_marks() {
        let m = markup_with_marks("src/main.rs", &[(0, 3)], "#7aa2f7");
        assert!(m.contains("<span foreground=\"#7aa2f7\" weight=\"bold\">src</span>"));
        assert!(m.ends_with("/main.rs"));
    }

    #[test]
    fn test_markup_merge_overlap() {
        let m = markup_with_marks("abcdef", &[(1, 3), (2, 4)], "#fff");
        assert!(m.contains(">bcd</span>"));
    }

    #[test]
    fn test_adjust_offset_basic() {
        assert_eq!(adjust_offset(0, 0, 20, 9), 0);
        assert_eq!(adjust_offset(8, 0, 20, 9), 0);
        assert_eq!(adjust_offset(9, 0, 20, 9), 1);
        assert_eq!(adjust_offset(19, 0, 20, 9), 11);
    }

    #[test]
    fn test_adjust_offset_scroll_up() {
        assert_eq!(adjust_offset(2, 5, 20, 9), 2);
    }

    #[test]
    fn test_adjust_offset_clamp() {
        assert_eq!(adjust_offset(19, 100, 20, 9), 11);
        assert_eq!(adjust_offset(0, 0, 0, 9), 0);
    }

    #[test]
    fn test_visible_count() {
        assert_eq!(visible_count(0, 20, 9), 9);
        assert_eq!(visible_count(15, 20, 9), 5);
        assert_eq!(visible_count(20, 20, 9), 0);
    }

    #[test]
    fn test_footer_text() {
        assert_eq!(footer_text(2, 41, 9), Some("3 of 41".to_string()));
        assert_eq!(footer_text(0, 9, 9), None);
        assert_eq!(footer_text(0, 10, 9), Some("1 of 10".to_string()));
    }

    #[test]
    fn test_place_popup_below() {
        let (x, y) = place_popup(100.0, 50.0, 16.0, 800, 600, 260, 100);
        assert_eq!(x, 100);
        assert_eq!(y, 66);
    }

    #[test]
    fn test_place_popup_above() {
        let (x, y) = place_popup(100.0, 550.0, 16.0, 800, 600, 260, 100);
        assert_eq!(x, 100);
        assert_eq!(y, 450);
    }

    #[test]
    fn test_place_popup_clamp_x() {
        let (x, _) = place_popup(700.0, 50.0, 16.0, 800, 600, 260, 100);
        assert_eq!(x, 540);
    }

    #[test]
    fn test_place_popup_clamp_y() {
        // Above the cursor: 590 - 100 = 490, which is on screen, so the
        // h - list_h fallback (500) is not used. Plain arithmetic gives 490.
        let (_, y) = place_popup(100.0, 590.0, 16.0, 800, 600, 260, 100);
        assert_eq!(y, 490);
    }

    #[test]
    fn test_grab_box_rect() {
        let hit = Hit { row: 2, col: 3, cells: 4, text: "x".into(), kind: crate::grab::Kind::Number };
        let (x, y, w, h) = grab_box_rect(&hit, 8.0, 16.0, 10.0, 20.0);
        assert_eq!(x, 34.0);
        assert_eq!(y, 52.0);
        assert_eq!(w, 32.0);
        assert_eq!(h, 16.0);
    }
}
