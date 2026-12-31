//! Small signs at the right edge of a prompt line: exit status and duration,
//! plus a thin mark at the left edge over the output rows of the last command.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::a11y;
use gtk4::prelude::*;
use gtk4::{pango, Label};
use vte4::prelude::*;

const MAX_LABELS: usize = 40;
const BADGE_SCALE: f64 = 0.78;
const BADGE_ALPHA: f64 = 0.55;
const FAIL_COLOR: &str = "#ff8f7a";
const GREY_COLOR: &str = "#9a9a9a";
const MARK_OK: &str = "vaanam-mark-ok";
const MARK_BAD: &str = "vaanam-mark-bad";
const BAND: &str = "vaanam-band";
const BAND_BAD: &str = "vaanam-band-bad";
/// The band begins this far left of the text, in the margin, so that it covers no letter.
const BAND_OUT: i32 = 11;

thread_local! {
    static MARK_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
    static MARK_ACCENT: RefCell<String> = RefCell::new(String::new());
}

/// One CSS provider for the whole process, holding the two mark classes.
/// Reloaded only when the accent colour changes.
fn mark_provider(display: &gtk4::gdk::Display, accent: &str) {
    MARK_PROVIDER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let p = gtk4::CssProvider::new();
            gtk4::style_context_add_provider_for_display(
                display,
                &p,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            *slot = Some(p);
        }
        let need = MARK_ACCENT.with(|a| a.borrow().as_str() != accent);
        if need {
            if let Some(p) = slot.as_ref() {
                let css = format!(
                    ".{ok} {{ background-color: {acc}; }}\n.{bad} {{ background-color: {FAIL_COLOR}; }}\n\
                     .{BAND} {{ border-radius: 7px; background-color: transparent; background-image: linear-gradient(to right, alpha({acc}, 0.20), alpha({acc}, 0.05)); box-shadow: inset 3px 0 0 alpha({acc}, 0.85); }}\n\
                     .{BAND}.{BAND_BAD} {{ background-image: linear-gradient(to right, alpha({FAIL_COLOR}, 0.26), alpha({FAIL_COLOR}, 0.05)); box-shadow: inset 3px 0 0 {FAIL_COLOR}; }}",
                    ok = MARK_OK, acc = accent, bad = MARK_BAD
                );
                crate::omarchy::style(&p, &css);
            }
            MARK_ACCENT.with(|a| *a.borrow_mut() = accent.to_string());
        }
    });
}

/// True for CJK / full-width / emoji characters (main ranges).
fn is_wide(c: char) -> bool {
    let u = c as u32;
    if u < 0x1100 {
        return false;
    }
    matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// Parse "#rrggbb" into 16-bit pango colour channels.
fn hex_rgb16(s: &str) -> Option<(u16, u16, u16)> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r as u16 * 257, g as u16 * 257, b as u16 * 257))
}

/// Display columns of a string, counting wide characters as two.
fn display_cols(s: &str) -> i64 {
    let mut n = 0i64;
    for c in s.chars() {
        n += if is_wide(c) { 2 } else { 1 };
    }
    n
}

/// Pure. Which badges are on the screen: input = (absolute row, text, kind),
/// top = first visible absolute row, rows = visible rows, ch = row height in px.
/// Output = (index, y in px) for those with top <= row < top + rows.
pub fn visible(badges: &[(i64, String, u8)], top: f64, rows: i64, ch: i64) -> Vec<(usize, i32)> {
    let bottom = top + rows as f64;
    let mut out = Vec::new();
    for (i, (row, _, _)) in badges.iter().enumerate() {
        let r = *row as f64;
        if r + 1.0 > top && r < bottom {
            let y = ((r - top) * ch as f64).round() as i32;
            out.push((i, y));
        }
    }
    out
}

/// Pure. Room check: a badge of `chars` characters fits only when the text of
/// the row ends at least 3 columns before it.
pub fn fits(row_text_cols: i64, cols: i64, chars: i64) -> bool {
    if chars <= 0 || cols <= 0 {
        return false;
    }
    let used = row_text_cols.max(0);
    used + chars + 3 <= cols
}

/// Pure. Badge colours and opacity for a ground colour. `None` is the sky.
pub fn colours_on(ground: Option<crate::schemes::Rgb>) -> (String, String, f64) {
    match ground {
        None => (FAIL_COLOR.to_string(), GREY_COLOR.to_string(), BADGE_ALPHA),
        Some(bg) => {
            if crate::schemes::luminance(bg) < 0.18 {
                (FAIL_COLOR.to_string(), GREY_COLOR.to_string(), BADGE_ALPHA)
            } else {
                let fail = match crate::schemes::parse_hex(FAIL_COLOR) {
                    Some(c) => c,
                    None => [0, 0, 0],
                };
                let grey = match crate::schemes::parse_hex(GREY_COLOR) {
                    Some(c) => c,
                    None => [0, 0, 0],
                };
                (
                    crate::schemes::hex(crate::schemes::lift(fail, bg, 5.0)),
                    crate::schemes::hex(crate::schemes::lift(grey, bg, 5.0)),
                    0.95,
                )
            }
        }
    }
}

pub struct Badges {
    fixed: gtk4::Fixed,
    term: vte4::Terminal,
    labels: RefCell<Vec<Label>>,
    label_text: RefCell<Vec<Option<String>>>,
    label_color: RefCell<Vec<Option<String>>>,
    label_font: RefCell<Vec<Option<String>>>,
    badges: RefCell<Vec<(i64, String, u8)>>,
    mark: RefCell<Option<(i64, i64, bool)>>,
    mark_box: gtk4::Box,
    sizer: gtk4::DrawingArea,
    bands: RefCell<Vec<gtk4::Box>>,
    band_rows: RefCell<Vec<(i64, bool)>>,
    mark_class: RefCell<&'static str>,
    fg: RefCell<String>,
    accent: RefCell<String>,
    fail: RefCell<String>,
    grey: RefCell<String>,
    alpha: Cell<f64>,
    enabled: Cell<bool>,
    pending: Cell<bool>,
    destroyed: Cell<bool>,
    shown: Cell<usize>,
    total: Cell<usize>,
    away: RefCell<Option<Rc<dyn Fn() -> bool>>>,
    followed: RefCell<Option<gtk4::Adjustment>>,
}

impl Badges {
    pub fn new(term: &vte4::Terminal) -> Rc<Self> {
        let fixed = gtk4::Fixed::new();
        fixed.set_can_target(false);
        fixed.set_can_focus(false);
        fixed.set_halign(gtk4::Align::Fill);
        fixed.set_valign(gtk4::Align::Fill);
        a11y::silent(&fixed);

        let mark_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        mark_box.set_size_request(2, 0);
        mark_box.set_halign(gtk4::Align::Start);
        mark_box.set_valign(gtk4::Align::Start);
        mark_box.set_can_target(false);
        mark_box.set_can_focus(false);
        mark_box.set_visible(false);
        // term.rs places the terminal, ghost and badges in one overlay with no
        // left padding, so the mark cannot sit 8 px left of the text; keep it
        // 2 px wide at 55 % opacity so the first letter shows through.
        mark_box.set_opacity(0.55);

        let display = term.display();
        mark_provider(&display, "#7aa2f7");
        mark_box.add_css_class(MARK_OK);
        fixed.put(&mark_box, 0.0, 0.0);
        // Nothing of a pane is drawn over its neighbour.
        fixed.set_overflow(gtk4::Overflow::Hidden);
        // Sees every change of size: VTE tells nothing when only its width changes (a split).
        let sizer = gtk4::DrawingArea::new();
        sizer.set_can_target(false);
        sizer.set_can_focus(false);
        a11y::silent(&sizer);

        let rc = Rc::new_cyclic(|_| Badges {
            fixed,
            term: term.clone(),
            labels: RefCell::new(Vec::new()),
            label_text: RefCell::new(Vec::new()),
            label_color: RefCell::new(Vec::new()),
            label_font: RefCell::new(Vec::new()),
            badges: RefCell::new(Vec::new()),
            mark: RefCell::new(None),
            mark_box,
            sizer,
            bands: RefCell::new(Vec::new()),
            band_rows: RefCell::new(Vec::new()),
            mark_class: RefCell::new(MARK_OK),
            fg: RefCell::new("#e6e6e6".to_string()),
            accent: RefCell::new("#7aa2f7".to_string()),
            fail: RefCell::new(FAIL_COLOR.to_string()),
            grey: RefCell::new(GREY_COLOR.to_string()),
            alpha: Cell::new(BADGE_ALPHA),
            enabled: Cell::new(true),
            pending: Cell::new(false),
            destroyed: Cell::new(false),
            shown: Cell::new(0),
            total: Cell::new(0),
            away: RefCell::new(None),
            followed: RefCell::new(None),
        });

        {
            let weak = Rc::downgrade(&rc);
            rc.sizer.connect_resize(move |_, _, _| {
                crate::crash::guard("resize", || {
                    if let Some(b) = weak.upgrade() {
                        b.schedule_place();
                        // Once more when VTE has counted its columns and wrapped the text again.
                        let weak = Rc::downgrade(&b);
                        crate::timers::timeout_add_local_once(std::time::Duration::from_millis(120), move || {
                            if let Some(b) = weak.upgrade() {
                                b.schedule_place();
                            }
                        });
                    }
                });
            });
        }

        {
            let weak = Rc::downgrade(&rc);
            term.connect_notify_local(Some("columns"), move |_, _| {
 crate::crash::guard("notify_local", || {
                if let Some(b) = weak.upgrade() {
                    b.schedule_place();
                }
            });
});
        }
        {
            let weak = Rc::downgrade(&rc);
            term.connect_notify_local(Some("rows"), move |_, _| {
 crate::crash::guard("notify_local", || {
                if let Some(b) = weak.upgrade() {
                    b.schedule_place();
                }
            });
});
        }

        rc
    }

    /// An empty layer over the whole pane; put it into the same overlay.
    pub fn sizer(&self) -> &gtk4::DrawingArea {
        &self.sizer
    }

    /// Listen to the adjustment that the terminal has now. The ScrolledWindow gives the terminal a new one.
    pub fn follow_scroll(self: &Rc<Self>) {
        let adj = match self.term.vadjustment() {
            Some(a) => a,
            None => return,
        };
        {
            let mut cur = self.followed.borrow_mut();
            if cur.as_ref().is_some_and(|a| a.as_ptr() == adj.as_ptr()) {
                return;
            }
            *cur = Some(adj.clone());
        }
        let weak = Rc::downgrade(self);
        adj.connect_value_changed(move |_| {
            crate::crash::guard("value_changed", || {
                if let Some(b) = weak.upgrade() {
                    b.schedule_place();
                }
            });
        });
    }

    pub fn widget(&self) -> &gtk4::Fixed {
        &self.fixed
    }

    /// New data. `mark` = (first row, last row, failed) of the last output.
    /// The rows where a command begins, and if it failed. Each gets a band of light, so that the eye finds
    /// the commands between their output.
    pub fn set_bands(&self, rows: Vec<(i64, bool)>) {
        *self.band_rows.borrow_mut() = rows;
    }

    fn place_bands(&self, top: f64, rows: i64, cw: i64, ch: i64, cols: i64) {
        let mut used = 0usize;
        let mut bands = self.bands.borrow_mut();
        if self.enabled.get() {
            let list = self.band_rows.borrow();
            for (row, bad) in list.iter().rev().take_while(|(r, _)| *r as f64 + 1.0 > top).filter(|(r, _)| (*r as f64) < top + rows as f64) {
                if used >= MAX_LABELS {
                    break;
                }
                if bands.len() <= used {
                    let b = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
                    b.add_css_class(BAND);
                    b.set_can_target(false);
                    b.set_can_focus(false);
                    self.fixed.put(&b, 0.0, 0.0);
                    bands.push(b);
                }
                let b = &bands[used];
                if *bad { b.add_css_class(BAND_BAD) } else { b.remove_css_class(BAND_BAD) }
                b.set_size_request((cols * cw) as i32 + BAND_OUT + 6, ch as i32);
                self.fixed.move_(b, -BAND_OUT as f64, ((*row as f64 - top) * ch as f64).round());
                b.set_visible(true);
                used += 1;
            }
        }
        for b in bands.iter().skip(used) {
            b.set_visible(false);
        }
    }

    pub fn set(&self, badges: Vec<(i64, String, u8)>, mark: Option<(i64, i64, bool)>) {
        if self.destroyed.get() {
            return;
        }
        *self.badges.borrow_mut() = badges;
        *self.mark.borrow_mut() = mark;
        self.place();
    }

    pub fn set_ground(&self, ground: Option<crate::schemes::Rgb>) {
        let (fail, grey, alpha) = colours_on(ground);
        *self.fail.borrow_mut() = fail;
        *self.grey.borrow_mut() = grey;
        self.alpha.set(alpha);
        let labels: Vec<Label> = self.labels.borrow().clone();
        for label in labels {
            label.set_opacity(alpha);
        }
        for c in self.label_color.borrow_mut().iter_mut() {
            *c = None;
        }
        self.place();
    }

    pub fn set_colors(&self, fg: &str, accent: &str) {
        if !fg.is_empty() {
            *self.fg.borrow_mut() = fg.to_string();
        }
        if !accent.is_empty() {
            *self.accent.borrow_mut() = accent.to_string();
            let display = self.term.display();
            mark_provider(&display, accent);
        }
        // Force re-application of label attributes and mark color.
        for t in self.label_text.borrow_mut().iter_mut() {
            *t = None;
        }
        for c in self.label_color.borrow_mut().iter_mut() {
            *c = None;
        }
        self.place();
    }

    pub fn set_enabled(&self, on: bool) {
        if self.enabled.get() == on {
            return;
        }
        self.enabled.set(on);
        if !on {
            self.hide_all();
        } else {
            self.place();
        }
    }

    pub fn set_away<F: Fn() -> bool + 'static>(&self, f: F) {
        *self.away.borrow_mut() = Some(Rc::new(f));
    }

    pub fn place_soon(self: &Rc<Self>) {
        self.schedule_place();
    }

    fn hide_all(&self) {
        for label in self.labels.borrow().iter() {
            if label.is_visible() {
                label.set_visible(false);
            }
        }
        if self.mark_box.is_visible() {
            self.mark_box.set_visible(false);
        }
        self.shown.set(0);
        for b in self.bands.borrow().iter() {
            b.set_visible(false);
        }
    }

    fn schedule_place(self: &Rc<Self>) {
        if self.destroyed.get() || self.pending.get() {
            return;
        }
        self.pending.set(true);
        let weak = Rc::downgrade(self);
        crate::timers::idle_add_local_once(move || {
            if let Some(b) = weak.upgrade() {
                b.pending.set(false);
                b.place();
            }
        });
    }

    fn scaled_font_desc(&self) -> Option<pango::FontDescription> {
        let desc = self.term.font_desc()?;
        let mut fd = desc.clone();
        let scale = self.term.font_scale();
        let size = fd.size();
        if size > 0 {
            let s = (size as f64) * scale * BADGE_SCALE;
            fd.set_size(s.max(1.0) as i32);
        }
        Some(fd)
    }

    fn label_for(&self, idx: usize) -> Label {
        let mut labels = self.labels.borrow_mut();
        while labels.len() <= idx && labels.len() < MAX_LABELS {
            let label = Label::new(None);
            label.set_halign(gtk4::Align::Start);
            label.set_valign(gtk4::Align::Start);
            label.set_can_target(false);
            label.set_can_focus(false);
            label.set_visible(false);
            label.set_opacity(self.alpha.get());
            label.set_ellipsize(pango::EllipsizeMode::None);
            self.fixed.put(&label, 0.0, 0.0);
            labels.push(label);
            self.label_text.borrow_mut().push(None);
            self.label_color.borrow_mut().push(None);
            self.label_font.borrow_mut().push(None);
        }
        labels[idx].clone()
    }

    fn apply_label(&self, idx: usize, label: &Label, text: &str, color: &str, failed: bool, font_key: &str, fd: &pango::FontDescription) {
        let need_text = self.label_text.borrow()[idx].as_deref() != Some(text);
        let need_color = self.label_color.borrow()[idx].as_deref() != Some(color);
        let need_font = self.label_font.borrow()[idx].as_deref() != Some(font_key);
        if need_text {
            label.set_text(text);
            self.label_text.borrow_mut()[idx] = Some(text.to_string());
            let name = if text.chars().all(|c| !c.is_alphanumeric()) {
                if failed { "failed".to_string() } else { "ok".to_string() }
            } else {
                text.to_string()
            };
            a11y::name(label, &name);
        }
        if need_color || need_font {
            let attrs = pango::AttrList::new();
            attrs.insert(pango::AttrFontDesc::new(fd));
            if let Some((r, g, b)) = hex_rgb16(color) {
                attrs.insert(pango::AttrColor::new_foreground(r, g, b));
            }
            label.set_attributes(Some(&attrs));
            self.label_color.borrow_mut()[idx] = Some(color.to_string());
            self.label_font.borrow_mut()[idx] = Some(font_key.to_string());
        }
    }

    /// Put the labels in place. Called by set(), on scroll and on resize.
    pub fn place(&self) {
        if self.destroyed.get() {
            return;
        }
        if !self.enabled.get() {
            self.hide_all();
            return;
        }
        let away = self.away.borrow().clone();
        if let Some(away) = away {
            if away() {
                self.hide_all();
                return;
            }
        }
        let cw = self.term.char_width();
        let ch = self.term.char_height();
        if cw <= 0 || ch <= 0 {
            self.hide_all();
            return;
        }
        let cols = self.term.column_count() as i64;
        let rows = self.term.row_count() as i64;
        if cols <= 0 || rows <= 0 {
            self.hide_all();
            return;
        }
        let top = crate::term::top_row(&self.term);

        let badges_snapshot: Vec<(i64, String, u8)> = self.badges.borrow().clone();
        self.total.set(badges_snapshot.len());
        let vis = visible(&badges_snapshot, top, rows, ch as i64);

        self.place_bands(top, rows, cw as i64, ch as i64, cols);

        let fd = match self.scaled_font_desc() {
            Some(fd) => fd,
            None => {
                self.hide_all();
                return;
            }
        };
        let font_key = fd.to_string();
        let fg = self.fg.borrow().clone();
        let accent = self.accent.borrow().clone();
        let fail = self.fail.borrow().clone();
        let grey = self.grey.borrow().clone();

        let mut used = 0usize;
        for (idx, y) in vis {
            if used >= MAX_LABELS {
                break;
            }
            let (row, text, kind) = &badges_snapshot[idx];
            let chars = text.chars().count() as i64;
            if chars <= 0 {
                continue;
            }
            // Read the row text to check room.
            let row_text = self
                .term
                .text_range_format(vte4::Format::Text, *row, 0, *row, cols)
                .0
                .map(|s| s.to_string())
                .unwrap_or_default();
            let trimmed = row_text.trim_end();
            let row_cols = display_cols(trimmed);
            if !fits(row_cols, cols, chars) {
                continue;
            }
            let color = if *kind == 1 { fail.as_str() } else { grey.as_str() };
            let label = self.label_for(used);
            self.apply_label(used, &label, text, color, *kind == 1, &font_key, &fd);
            // Show before measuring: GTK gives 0 for a hidden widget, and the
            // badge would then stand one label width too far right.
            if !label.is_visible() {
                label.set_visible(true);
            }
            let (_, nat_w, _, _) = label.measure(gtk4::Orientation::Horizontal, -1);
            let (_, nat_h, _, _) = label.measure(gtk4::Orientation::Vertical, -1);
            let x = (cols as f64 * cw as f64 - nat_w as f64).max(0.0);
            let y_off = ((ch as f64 - nat_h as f64) / 2.0).max(0.0);
            self.fixed.move_(&label, x, y as f64 + y_off);
            used += 1;
        }
        self.shown.set(used);

        // Hide unused labels.
        {
            let labels = self.labels.borrow();
            for i in used..labels.len() {
                if labels[i].is_visible() {
                    labels[i].set_visible(false);
                }
            }
        }

        // Mark.
        let mark_opt = *self.mark.borrow();
        let mut desired: Option<&'static str> = None;
        match mark_opt {
            Some((first, last, failed)) => {
                let vis_first = first.max(top.floor() as i64);
                let vis_last = last.min((top + rows as f64).ceil() as i64 - 1);
                if vis_first <= vis_last {
                    let y = ((vis_first as f64 - top) * ch as f64).max(0.0).round();
                    let y_end = ((vis_last as f64 + 1.0 - top) * ch as f64)
                        .min(rows as f64 * ch as f64)
                        .round();
                    let h = (y_end - y).max(1.0);
                    self.mark_box.set_size_request(2, h as i32);
                    self.mark_box.queue_resize();
                    self.fixed.queue_resize();
                    self.fixed.move_(&self.mark_box, 0.0, y);
                    if !self.mark_box.is_visible() {
                        self.mark_box.set_visible(true);
                    }
                    desired = Some(if failed { MARK_BAD } else { MARK_OK });
                } else if self.mark_box.is_visible() {
                    self.mark_box.set_visible(false);
                }
            }
            None => {
                if self.mark_box.is_visible() {
                    self.mark_box.set_visible(false);
                }
            }
        }
        if let Some(cls) = desired {
            let mut cur = self.mark_class.borrow_mut();
            if *cur != cls {
                self.mark_box.remove_css_class(*cur);
                self.mark_box.add_css_class(cls);
                *cur = cls;
            }
        }
        let _ = (fg, accent); // kept for state; colours are applied through the shared provider.
    }

    pub fn state_line(&self) -> String {
        let total = self.total.get();
        let shown = self.shown.get();
        let badges = self.badges.borrow();
        let mut texts: Vec<String> = Vec::new();
        for (_, t, _) in badges.iter().take(shown) {
            texts.push(t.clone());
        }
        let mark_s = match *self.mark.borrow() {
            Some((a, b, f)) => format!("mark={}..{} failed={}", a, b, f),
            None => "mark=none".to_string(),
        };
        let bands = self.bands.borrow().iter().filter(|b| b.is_visible()).count();
        let ch = self.term.char_height();
        let mut at: Vec<i64> = Vec::new();
        if ch > 0 {
            for b in self.bands.borrow().iter() {
                if b.is_visible() {
                    let (_, y) = self.fixed.child_position(b);
                    at.push((y / ch as f64).round() as i64);
                }
            }
        }
        at.sort_unstable();
        let at_s = if at.is_empty() {
            "-".to_string()
        } else {
            at.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(",")
        };
        let cw = self.term.char_width();
        let cols = self.term.column_count() as i64;
        let mut right = 0i32;
        if cw > 0 && cols > 0 {
            let edge = cols as f64 * cw as f64;
            let mut max_r = f64::MIN;
            let labels = self.labels.borrow().clone();
            for label in labels.iter() {
                if label.is_visible() {
                    let (x, _) = self.fixed.child_position(label);
                    let (_, nat_w, _, _) = label.measure(gtk4::Orientation::Horizontal, -1);
                    let r = x + nat_w as f64 - edge;
                    if r > max_r {
                        max_r = r;
                    }
                }
            }
            if max_r != f64::MIN {
                right = max_r.round() as i32;
            }
        }
        format!(
            "BADGES total={} shown={} [{}] {} right={} bands={} at={}",
            total,
            shown,
            texts.join("|"),
            mark_s,
            right,
            bands,
            at_s
        )
    }
}

impl Drop for Badges {
    fn drop(&mut self) {
        self.destroyed.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_basic() {
        let b = vec![
            (0, "a".to_string(), 0),
            (5, "b".to_string(), 1),
            (10, "c".to_string(), 2),
        ];
        let v = visible(&b, 0.0, 10, 20);
        assert_eq!(v, vec![(0, 0), (1, 100)]);
    }

    #[test]
    fn visible_scrolled() {
        let b = vec![
            (0, "a".to_string(), 0),
            (5, "b".to_string(), 1),
            (10, "c".to_string(), 2),
        ];
        let v = visible(&b, 5.0, 10, 20);
        assert_eq!(v, vec![(1, 0), (2, 100)]);
    }

    #[test]
    fn visible_empty() {
        let b: Vec<(i64, String, u8)> = vec![];
        assert!(visible(&b, 0.0, 10, 20).is_empty());
    }

    #[test]
    fn visible_outside() {
        let b = vec![(100, "x".to_string(), 0)];
        assert!(visible(&b, 0.0, 10, 20).is_empty());
    }

    #[test]
    fn visible_boundary() {
        let b = vec![(10, "x".to_string(), 0)];
        // rows = 10 shows rows 0..=9, so row 10 is the first row below the view.
        assert!(visible(&b, 0.0, 10, 20).is_empty());
        assert_eq!(visible(&b, 0.0, 11, 20), vec![(0, 200)]);
        assert!(visible(&b, 0.0, 9, 20).is_empty());
    }

    #[test]
    fn fits_basic() {
        assert!(fits(0, 80, 10));
        assert!(fits(60, 80, 10));
        assert!(!fits(68, 80, 10));
        assert!(fits(67, 80, 10));
    }

    #[test]
    fn fits_edges() {
        assert!(!fits(0, 0, 10));
        assert!(!fits(0, 80, 0));
        assert!(!fits(0, 80, -1));
        assert!(fits(-5, 80, 10));
        assert!(!fits(80, 80, 1));
    }

    #[test]
    fn fits_exact() {
        assert!(fits(10, 23, 10));
        assert!(!fits(10, 22, 10));
    }

    #[test]
    fn display_cols_ascii() {
        assert_eq!(display_cols("abc"), 3);
        assert_eq!(display_cols(""), 0);
    }

    #[test]
    fn display_cols_wide() {
        assert_eq!(display_cols("\u{65e5}\u{672c}"), 4);
        assert_eq!(display_cols("a\u{65e5}b"), 4);
    }

    #[test]
    fn is_wide_edges() {
        assert!(!is_wide('a'));
        assert!(is_wide('\u{1100}'));
        assert!(is_wide('\u{65e5}'));
        assert!(!is_wide('\u{00e9}'));
    }

    #[test]
    fn colours_on_sky_and_dark() {
        assert_eq!(
            colours_on(None),
            (FAIL_COLOR.to_string(), GREY_COLOR.to_string(), BADGE_ALPHA)
        );
        assert_eq!(
            colours_on(Some([20, 22, 30])),
            (FAIL_COLOR.to_string(), GREY_COLOR.to_string(), BADGE_ALPHA)
        );
    }

    #[test]
    fn colours_on_light_ground() {
        let bg = [243, 233, 210];
        let (fail, grey, alpha) = colours_on(Some(bg));
        assert!(alpha >= 0.9);
        let f = crate::schemes::parse_hex(&fail).unwrap_or([0, 0, 0]);
        let g = crate::schemes::parse_hex(&grey).unwrap_or([0, 0, 0]);
        assert!(
            crate::schemes::ratio(f, bg) >= 4.5,
            "fail {} ratio {}",
            fail,
            crate::schemes::ratio(f, bg)
        );
        assert!(
            crate::schemes::ratio(g, bg) >= 4.5,
            "grey {} ratio {}",
            grey,
            crate::schemes::ratio(g, bg)
        );
    }

    #[test]
    fn visible_negative_top() {
        let b = vec![(0, "a".to_string(), 0)];
        let v = visible(&b, -1.0, 5, 10);
        assert_eq!(v, vec![(0, 10)]);
    }
}
