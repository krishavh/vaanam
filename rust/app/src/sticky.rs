//! Sticky command header and scrollback map for a terminal pane.
//!
//! Pure helpers `owner` and `marks` are unit-tested. The widget part listens
//! to the terminal's vadjustment and updates at most once per frame.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, DrawingArea, Label};
use vte4::prelude::*;

const HEADER_BG: &str = "rgba(8,11,20,0.97)";
const FAIL_COLOR: &str = "#ff6b7f";
const MAP_WIDTH: i32 = 10;
const MAP_BAR_W: i32 = 6;
const MAP_BAR_H: i32 = 2;
const MAP_FADE_MS: u64 = 1600;
const HEADER_FADE_MS: u64 = 90;
const HEADER_FADE_STEP_MS: u64 = 15;

/// Pure. `cmds` = (row of the prompt line, command line, exit, ms) sorted by
/// row; `top` = first visible row; `cursor_row` = absolute row of the cursor.
/// Which command owns the row `top`? None when the prompt line itself is
/// visible (row >= top), when there is no command, or its line is empty.
pub fn owner(
    cmds: &[(i64, String, Option<i32>, Option<i64>)],
    top: i64,
    _cursor_row: i64,
) -> Option<usize> {
    let mut idx: Option<usize> = None;
    for (i, (row, _, _, _)) in cmds.iter().enumerate() {
        if *row < top {
            idx = Some(i);
        } else {
            break;
        }
    }
    let i = idx?;
    let (_, line, _, _) = &cmds[i];
    if line.is_empty() {
        return None;
    }
    // If the next command's prompt row is exactly `top`, the prompt line is
    // visible, so no command owns the row.
    if i + 1 < cmds.len() && cmds[i + 1].0 == top {
        return None;
    }
    Some(i)
}

/// Pure. Marks for the map: (y 0..1, kind) kind 0 = normal, 1 = failed,
/// 2 = took 10 s or longer; at most one mark for each 3 px of `height`:
/// a failed one wins, then a long one.
pub fn marks(
    cmds: &[(i64, String, Option<i32>, Option<i64>)],
    first: i64,
    last: i64,
    height: i32,
) -> Vec<(f64, u8)> {
    if height <= 0 || last <= first {
        return Vec::new();
    }
    let span = (last - first) as f64;
    let mut bins: std::collections::HashMap<i32, (f64, u8, u8)> =
        std::collections::HashMap::new();
    for (row, _, exit, ms) in cmds {
        if *row < first || *row >= last {
            continue;
        }
        let y = ((*row - first) as f64 / span).clamp(0.0, 1.0);
        let kind = if let Some(code) = exit {
            if *code != 0 {
                1u8
            } else if let Some(m) = ms {
                if *m >= 10_000 {
                    2u8
                } else {
                    0u8
                }
            } else {
                0u8
            }
        } else {
            0u8
        };
        let prio = match kind {
            1 => 2u8,
            2 => 1u8,
            _ => 0u8,
        };
        let bin = (y * height as f64 / 3.0).floor() as i32;
        let entry = bins.entry(bin).or_insert((y, kind, prio));
        if prio > entry.2 {
            *entry = (y, kind, prio);
        }
    }
    let mut out: Vec<(f64, u8)> = bins.into_values().map(|(y, k, _)| (y, k)).collect();
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

pub struct Sticky {
    term: vte4::Terminal,
    header: gtk4::Box,
    header_prompt: Label,
    header_cmd: Label,
    header_time: Label,
    header_exit: Label,
    map: DrawingArea,
    cmds: RefCell<Vec<(i64, String, Option<i32>, Option<i64>)>>,
    enabled: Cell<bool>,
    jump_cb: RefCell<Option<Box<dyn Fn(i64)>>>,
    accent: RefCell<String>,
    fg: RefCell<String>,
    font: RefCell<String>,
    px: Cell<f64>,
    pending: Cell<bool>,
    destroyed: Cell<bool>,
    header_shown: Cell<bool>,
    header_opacity: Cell<f64>,
    header_fade_gen: Cell<u64>,
    map_visible_until: Cell<i64>,
    map_hover: Cell<bool>,
    map_marks: RefCell<Vec<(f64, u8)>>,
    map_first: Cell<i64>,
    map_last: Cell<i64>,
    map_height: Cell<i32>,
    me: RefCell<Weak<Sticky>>,
}

impl Sticky {
    pub fn new(term: &vte4::Terminal) -> Rc<Self> {
        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        header.set_valign(gtk4::Align::Start);
        header.set_halign(gtk4::Align::Fill);
        header.set_hexpand(true);
        header.set_can_focus(false);
        header.set_can_target(true);
        header.set_visible(false);
        header.set_opacity(0.0);
        header.add_css_class("vaanam-sticky-header");

        let header_prompt = Label::new(Some("\u{276f}"));
        header_prompt.set_valign(gtk4::Align::Center);
        header_prompt.set_can_focus(false);
        header_prompt.set_can_target(false);

        let header_cmd = Label::new(None);
        header_cmd.set_valign(gtk4::Align::Center);
        header_cmd.set_hexpand(true);
        header_cmd.set_halign(gtk4::Align::Start);
        header_cmd.set_ellipsize(pango::EllipsizeMode::End);
        header_cmd.set_can_focus(false);
        header_cmd.set_can_target(false);

        let header_time = Label::new(None);
        header_time.set_valign(gtk4::Align::Center);
        header_time.set_can_focus(false);
        header_time.set_can_target(false);

        let header_exit = Label::new(None);
        header_exit.set_valign(gtk4::Align::Center);
        header_exit.set_can_focus(false);
        header_exit.set_can_target(false);

        header.append(&header_prompt);
        header.append(&header_cmd);
        header.append(&header_time);
        header.append(&header_exit);

        let map = DrawingArea::new();
        map.set_halign(gtk4::Align::End);
        map.set_valign(gtk4::Align::Fill);
        map.set_size_request(MAP_WIDTH, -1);
        map.set_can_focus(false);
        map.set_can_target(true);
        map.set_hexpand(false);
        map.set_vexpand(true);

        let rc = Rc::new_cyclic(|weak| Sticky {
            term: term.clone(),
            header,
            header_prompt,
            header_cmd,
            header_time,
            header_exit,
            map,
            cmds: RefCell::new(Vec::new()),
            enabled: Cell::new(true),
            jump_cb: RefCell::new(None),
            accent: RefCell::new("#7aa2f7".to_string()),
            fg: RefCell::new("#e6e6e6".to_string()),
            font: RefCell::new("Ubuntu Mono 13".to_string()),
            px: Cell::new(13.0),
            pending: Cell::new(false),
            destroyed: Cell::new(false),
            header_shown: Cell::new(false),
            header_opacity: Cell::new(0.0),
            header_fade_gen: Cell::new(0),
            map_visible_until: Cell::new(0),
            map_hover: Cell::new(false),
            map_marks: RefCell::new(Vec::new()),
            map_first: Cell::new(0),
            map_last: Cell::new(0),
            map_height: Cell::new(0),
            me: RefCell::new(weak.clone()),
        });

        install_css(&term.display());

        // Adjustment listeners.
        if let Some(adj) = term.vadjustment() {
            let weak = Rc::downgrade(&rc);
            adj.connect_value_changed(move |_| {
 crate::crash::guard("value_changed", || {
                if let Some(s) = weak.upgrade() {
                    s.schedule_update();
                }
            });
});
            let weak = Rc::downgrade(&rc);
            adj.connect_changed(move |_| {
 crate::crash::guard("changed", || {
                if let Some(s) = weak.upgrade() {
                    s.schedule_update();
                }
            });
});
        }

        // Map draw.
        {
            let weak = Rc::downgrade(&rc);
            rc.map.set_draw_func(move |area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if let Some(s) = weak.upgrade() {
                    s.draw_map(area, cr, w, h);
                }
            });
});
        }

        // Map click and drag.
        {
            let weak = Rc::downgrade(&rc);
            let click = gtk4::GestureClick::new();
            click.set_button(0);
            click.connect_pressed(move |_, _n, x, y| {
 crate::crash::guard("pressed", || {
                if let Some(s) = weak.upgrade() {
                    s.map_click(x, y);
                }
            });
});
            rc.map.add_controller(click);
        }
        {
            let weak = Rc::downgrade(&rc);
            let drag = gtk4::GestureDrag::new();
            drag.connect_drag_update(move |_, _dx, dy| {
 crate::crash::guard("drag_update", || {
                if let Some(s) = weak.upgrade() {
                    s.map_drag(dy);
                }
            });
});
            rc.map.add_controller(drag);
        }
        {
            let weak = Rc::downgrade(&rc);
            let motion = gtk4::EventControllerMotion::new();
            motion.connect_enter(move |_, _x, _y| {
 crate::crash::guard("enter", || {
                if let Some(s) = weak.upgrade() {
                    s.map_hover.set(true);
                    s.map.queue_draw();
                }
            });
});
            let weak = Rc::downgrade(&rc);
            motion.connect_leave(move |_| {
 crate::crash::guard("leave", || {
                if let Some(s) = weak.upgrade() {
                    s.map_hover.set(false);
                    s.map.queue_draw();
                }
            });
});
            rc.map.add_controller(motion);
        }

        // Header click.
        {
            let weak = Rc::downgrade(&rc);
            let click = gtk4::GestureClick::new();
            click.set_button(0);
            click.connect_pressed(move |_, _n, _x, _y| {
 crate::crash::guard("pressed", || {
                if let Some(s) = weak.upgrade() {
                    s.header_click();
                }
            });
});
            rc.header.add_controller(click);
        }

        rc
    }

    pub fn header(&self) -> &gtk4::Box {
        &self.header
    }

    pub fn map(&self) -> &gtk4::DrawingArea {
        &self.map
    }

    pub fn set_commands(&self, cmds: Vec<(i64, String, Option<i32>, Option<i64>)>) {
        if self.destroyed.get() {
            return;
        }
        *self.cmds.borrow_mut() = cmds;
        self.schedule_update();
        self.map.queue_draw();
    }

    pub fn set_colors(&self, accent: &str, fg: &str, font: &str, px: f64) {
        if !accent.is_empty() {
            *self.accent.borrow_mut() = accent.to_string();
        }
        if !fg.is_empty() {
            *self.fg.borrow_mut() = fg.to_string();
        }
        if !font.is_empty() {
            *self.font.borrow_mut() = font.to_string();
        }
        if px > 0.0 {
            self.px.set(px);
        }
        self.apply_header_style();
        self.map.queue_draw();
    }

    pub fn set_enabled(&self, on: bool) {
        if self.enabled.get() == on {
            return;
        }
        self.enabled.set(on);
        if !on {
            self.hide_header();
        } else {
            self.schedule_update();
        }
        self.map.queue_draw();
    }

    pub fn connect_jump<F: Fn(i64) + 'static>(&self, f: F) {
        *self.jump_cb.borrow_mut() = Some(Box::new(f));
    }

    fn schedule_update(&self) {
        if self.destroyed.get() || self.pending.get() {
            return;
        }
        self.pending.set(true);
        let weak = self.me.borrow().clone();
        crate::timers::idle_add_local_once(move || {
            if let Some(s) = weak.upgrade() {
                s.pending.set(false);
                s.update();
            }
        });
    }

    fn update(&self) {
        if self.destroyed.get() {
            return;
        }
        if self.term.vadjustment().is_none() {
            self.hide_header();
            return;
        }
        let (lo, upper) = crate::term::rows_total(&self.term);
        let page = crate::term::page_rows(&self.term);
        let alt = upper - lo <= page + 0.5;
        let rows = self.term.row_count();
        if !self.enabled.get() || alt || rows < 6 {
            self.hide_header();
            self.map.set_visible(false);
            return;
        }
        self.map.set_visible(true);

        let top = crate::term::top_row(&self.term).floor() as i64;
        let cursor_row = upper as i64 - 1;
        let cmds = self.cmds.borrow().clone();
        let idx = owner(&cmds, top, cursor_row);
        if let Some(i) = idx {
            let (row, line, exit, ms) = &cmds[i];
            self.show_header(*row, line, *exit, *ms);
        } else {
            self.hide_header();
        }

        // Map marks.
        let (first, last) = crate::term::rows_total(&self.term);
        let first = first as i64;
        let last = last as i64;
        let h = self.map.height();
        let m = marks(&cmds, first, last, h);
        *self.map_marks.borrow_mut() = m;
        self.map_first.set(first);
        self.map_last.set(last);
        self.map_height.set(h);
        self.map.queue_draw();
    }

    fn show_header(&self, row: i64, line: &str, exit: Option<i32>, ms: Option<i64>) {
        let failed = matches!(exit, Some(c) if c != 0);
        let accent = self.accent.borrow().clone();
        let color = if failed { FAIL_COLOR } else { accent.as_str() };
        self.header_prompt.set_markup(&format!(
            "<span foreground=\"{}\">{}</span>",
            color, "\u{276f}"
        ));
        self.header_cmd.set_text(line);
        let time_text = ms.map(crate::cmdlog::dur).unwrap_or_default();
        self.header_time.set_text(&time_text);
        let exit_text = if failed {
            format!("exit {}", exit.unwrap_or(0))
        } else {
            String::new()
        };
        self.header_exit.set_text(&exit_text);
        self.apply_header_style();

        if !self.header_shown.get() {
            self.header_shown.set(true);
            self.header.set_visible(true);
            self.fade_header_to(1.0);
        }
        // Store the row for click.
        self.header.set_tooltip_text(Some(&format!("row {}", row)));
    }

    fn hide_header(&self) {
        if !self.header_shown.get() {
            return;
        }
        self.header_shown.set(false);
        self.fade_header_to(0.0);
    }

    fn fade_header_to(&self, target: f64) {
        let gen = self.header_fade_gen.get().wrapping_add(1);
        self.header_fade_gen.set(gen);
        let weak = self.me.borrow().clone();
        let start = self.header_opacity.get();
        let steps = (HEADER_FADE_MS / HEADER_FADE_STEP_MS).max(1);
        let mut step = 0u64;
        crate::timers::timeout_add_local(
            std::time::Duration::from_millis(HEADER_FADE_STEP_MS),
            move || {
                let s = match weak.upgrade() {
                    Some(s) => s,
                    None => return glib::ControlFlow::Break,
                };
                if s.destroyed.get() || s.header_fade_gen.get() != gen {
                    return glib::ControlFlow::Break;
                }
                step += 1;
                let t = (step as f64 / steps as f64).min(1.0);
                let op = start + (target - start) * t;
                s.header_opacity.set(op);
                s.header.set_opacity(op);
                if t >= 1.0 {
                    if target <= 0.0 {
                        s.header.set_visible(false);
                    }
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            },
        );
    }

    fn apply_header_style(&self) {
        let font = self.font.borrow().clone();
        let px = self.px.get();
        let fd = pango::FontDescription::from_string(&font);
        let mut fd = fd;
        fd.set_size((px * pango::SCALE as f64) as i32);
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontDesc::new(&fd));
        self.header_cmd.set_attributes(Some(&attrs));
        self.header_prompt.set_attributes(Some(&attrs));
        let small = pango::FontDescription::from_string("Ubuntu Sans 11");
        let attrs_small = pango::AttrList::new();
        attrs_small.insert(pango::AttrFontDesc::new(&small));
        self.header_time.set_attributes(Some(&attrs_small));
        self.header_exit.set_attributes(Some(&attrs_small));
        self.header_time.set_opacity(0.55);
        self.header_exit.set_opacity(0.55);
        let fg = self.fg.borrow().clone();
        self.header_cmd.set_markup(&format!(
            "<span foreground=\"{}\">{}</span>",
            fg,
            glib::markup_escape_text(&self.header_cmd.text())
        ));
    }

    fn header_click(&self) {
        let row = self
            .header
            .tooltip_text()
            .and_then(|t| t.strip_prefix("row ").and_then(|s| s.parse::<i64>().ok()));
        if let Some(r) = row {
            if let Some(cb) = self.jump_cb.borrow().as_ref() {
                cb(r);
            }
        }
    }

    fn map_click(&self, _x: f64, y: f64) {
        let h = self.map.height() as f64;
        if h <= 0.0 {
            return;
        }
        let norm = (y / h).clamp(0.0, 1.0);
        // Check for a mark within 4 px.
        let marks = self.map_marks.borrow().clone();
        let mut best: Option<(f64, u8)> = None;
        for (my, kind) in &marks {
            let py = my * h;
            if (py - y).abs() <= 4.0 {
                if best.is_none() || *my < best.unwrap().0 {
                    best = Some((*my, *kind));
                }
            }
        }
        if let Some((my, _)) = best {
            let first = self.map_first.get();
            let last = self.map_last.get();
            if last > first {
                let row = first + ((my * (last - first) as f64).round() as i64);
                if let Some(cb) = self.jump_cb.borrow().as_ref() {
                    cb(row);
                }
                return;
            }
        }
        let (lo, upper) = crate::term::rows_total(&self.term);
        let page = crate::term::page_rows(&self.term);
        let val = (lo + norm * (upper - lo) - page / 2.0).clamp(lo, (upper - page).max(lo));
        crate::term::set_top_row(&self.term, val);
        self.map_visible_until.set(
            glib::monotonic_time() / 1_000_000 + MAP_FADE_MS as i64,
        );
        self.map.queue_draw();
    }

    fn map_drag(&self, _dy: f64) {
        // Drag updates are relative; use the current pointer position via the
        // gesture's last y is not available here, so we scroll by the delta.
        let (lo, upper) = crate::term::rows_total(&self.term);
        let page = crate::term::page_rows(&self.term);
        let h = self.map.height() as f64;
        if h > 0.0 {
            let delta = _dy / h * (upper - lo);
            let cur = crate::term::top_row(&self.term);
            let val = (cur + delta).clamp(lo, (upper - page).max(lo));
            crate::term::set_top_row(&self.term, val);
        }
        self.map_visible_until.set(
            glib::monotonic_time() / 1_000_000 + MAP_FADE_MS as i64,
        );
        self.map.queue_draw();
    }

    fn draw_map(&self, _area: &DrawingArea, cr: &gtk4::cairo::Context, w: i32, h: i32) {
        if self.destroyed.get() || !self.enabled.get() {
            return;
        }
        let (lo, upper) = crate::term::rows_total(&self.term);
        let page = crate::term::page_rows(&self.term);
        if upper - lo <= page + 0.5 {
            return;
        }
        let now = glib::monotonic_time() / 1_000_000;
        let visible = self.map_hover.get() || now < self.map_visible_until.get();
        let alpha = if visible { 1.0 } else { 0.35 };

        // Visible part of the scrollback as a soft white area.
        let top = crate::term::top_row(&self.term);
        let all = (upper - lo).max(1.0);
        let y0 = ((top - lo) / all) * h as f64;
        let y1 = ((top + page - lo) / all) * h as f64;
        let [r, g, b] = crate::omarchy::white();
        cr.set_source_rgba(r, g, b, 0.10 * alpha);
        cr.rectangle((w - MAP_BAR_W) as f64, y0, MAP_BAR_W as f64, (y1 - y0).max(1.0));
        fill(cr);

        // Marks.
        let marks = self.map_marks.borrow().clone();
        for (my, kind) in marks {
            let y = my * h as f64;
            let (r, g, b, a) = match kind {
                1 => (1.0, 0.42, 0.50, 0.90),
                2 => (1.0, 0.82, 0.54, 0.80),
                _ => {
                    let accent = self.accent.borrow();
                    let (r, g, b) = hex_rgb(&accent);
                    (r, g, b, 0.45)
                }
            };
            cr.set_source_rgba(r, g, b, a * alpha);
            cr.rectangle((w - MAP_BAR_W) as f64, y - MAP_BAR_H as f64 / 2.0, MAP_BAR_W as f64, MAP_BAR_H as f64);
            fill(cr);
        }
    }
}

/// CSS for the header, once for the process: every terminal has a header of its own.
fn install_css(display: &gtk4::gdk::Display) {
    thread_local! {
        static DONE: Cell<bool> = const { Cell::new(false) };
    }
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    let provider = gtk4::CssProvider::new();
    crate::omarchy::style(&provider, &format!(
        ".vaanam-sticky-header {{ background-color: {}; border-bottom: 1px solid rgba(255,255,255,0.12); padding: 4px 8px; }}",
        HEADER_BG
    ));
    gtk4::style_context_add_provider_for_display(display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

impl Drop for Sticky {
    fn drop(&mut self) {
        self.destroyed.set(true);
    }
}

fn fill(cr: &gtk4::cairo::Context) {
    if let Err(e) = cr.fill() {
        eprintln!("sticky: cairo fill: {}", e);
    }
}

fn hex_rgb(s: &str) -> (f64, f64, f64) {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return (0.48, 0.64, 0.97);
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64 / 255.0;
    (r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(row: i64, line: &str, exit: Option<i32>, ms: Option<i64>) -> (i64, String, Option<i32>, Option<i64>) {
        (row, line.to_string(), exit, ms)
    }

    #[test]
    fn owner_basic() {
        let cmds = vec![
            cmd(10, "ls", Some(0), Some(100)),
            cmd(20, "cargo test", Some(0), Some(5000)),
        ];
        assert_eq!(owner(&cmds, 15, 30), Some(0));
        assert_eq!(owner(&cmds, 25, 30), Some(1));
    }

    #[test]
    fn owner_prompt_visible() {
        let cmds = vec![cmd(10, "ls", Some(0), Some(100))];
        assert_eq!(owner(&cmds, 10, 20), None);
        assert_eq!(owner(&cmds, 9, 20), None);
    }

    #[test]
    fn owner_empty_line() {
        let cmds = vec![cmd(10, "", Some(0), Some(100))];
        assert_eq!(owner(&cmds, 15, 20), None);
    }

    #[test]
    fn owner_no_commands() {
        let cmds: Vec<(i64, String, Option<i32>, Option<i64>)> = vec![];
        assert_eq!(owner(&cmds, 15, 20), None);
    }

    #[test]
    fn owner_next_prompt_at_top() {
        let cmds = vec![
            cmd(10, "ls", Some(0), Some(100)),
            cmd(20, "pwd", Some(0), Some(10)),
        ];
        assert_eq!(owner(&cmds, 20, 30), None);
    }

    #[test]
    fn marks_basic() {
        let cmds = vec![
            cmd(10, "ls", Some(0), Some(100)),
            cmd(20, "false", Some(1), Some(100)),
            cmd(30, "sleep 20", Some(0), Some(20_000)),
        ];
        let m = marks(&cmds, 0, 100, 300);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].1, 0);
        assert_eq!(m[1].1, 1);
        assert_eq!(m[2].1, 2);
    }

    #[test]
    fn marks_bucket_priority() {
        let cmds = vec![
            cmd(10, "a", Some(0), Some(100)),
            cmd(11, "b", Some(1), Some(100)),
            cmd(12, "c", Some(0), Some(20_000)),
        ];
        // height 3 => one bin of 3 px, all in same bin.
        let m = marks(&cmds, 0, 100, 3);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, 1); // failed wins
    }

    #[test]
    fn marks_long_wins_over_normal() {
        let cmds = vec![
            cmd(10, "a", Some(0), Some(100)),
            cmd(11, "b", Some(0), Some(20_000)),
        ];
        let m = marks(&cmds, 0, 100, 3);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, 2);
    }

    #[test]
    fn marks_outside_range() {
        let cmds = vec![cmd(10, "ls", Some(0), Some(100))];
        assert!(marks(&cmds, 20, 30, 100).is_empty());
        assert!(marks(&cmds, 0, 5, 100).is_empty());
    }

    #[test]
    fn marks_zero_height() {
        let cmds = vec![cmd(10, "ls", Some(0), Some(100))];
        assert!(marks(&cmds, 0, 100, 0).is_empty());
        assert!(marks(&cmds, 0, 100, -5).is_empty());
    }

    #[test]
    fn marks_empty_range() {
        let cmds = vec![cmd(10, "ls", Some(0), Some(100))];
        assert!(marks(&cmds, 10, 10, 100).is_empty());
        assert!(marks(&cmds, 20, 10, 100).is_empty());
    }

    #[test]
    fn marks_running_command_normal() {
        let cmds = vec![cmd(10, "sleep 100", None, None)];
        let m = marks(&cmds, 0, 100, 100);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, 0);
    }

    #[test]
    fn marks_exit_zero_long() {
        let cmds = vec![cmd(10, "sleep 10", Some(0), Some(10_000))];
        let m = marks(&cmds, 0, 100, 100);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, 2);
    }

    #[test]
    fn marks_exit_nonzero_short() {
        let cmds = vec![cmd(10, "false", Some(1), Some(50))];
        let m = marks(&cmds, 0, 100, 100);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].1, 1);
    }

    #[test]
    fn marks_y_normalized() {
        let cmds = vec![cmd(50, "ls", Some(0), Some(100))];
        let m = marks(&cmds, 0, 100, 100);
        assert_eq!(m.len(), 1);
        assert!((m[0].0 - 0.5).abs() < 1e-9);
    }

    #[test]
    fn marks_multiple_bins() {
        let cmds = vec![
            cmd(10, "a", Some(0), Some(100)),
            cmd(50, "b", Some(0), Some(100)),
            cmd(90, "c", Some(0), Some(100)),
        ];
        let m = marks(&cmds, 0, 100, 300);
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn owner_cursor_row_ignored() {
        let cmds = vec![cmd(10, "ls", Some(0), Some(100))];
        assert_eq!(owner(&cmds, 15, 0), Some(0));
        assert_eq!(owner(&cmds, 15, 100), Some(0));
    }

    #[test]
    fn constants_are_used() {
        assert!(!HEADER_BG.is_empty());
        assert!(!FAIL_COLOR.is_empty());
        assert!(MAP_WIDTH > 0);
        assert!(MAP_BAR_W > 0);
        assert!(MAP_BAR_H > 0);
        assert!(MAP_FADE_MS > 0);
        assert!(HEADER_FADE_MS > 0);
        assert!(HEADER_FADE_STEP_MS > 0);
    }

    #[test]
    fn hex_rgb_parses() {
        let (r, g, b) = hex_rgb("#7aa2f7");
        assert!((r - 122.0 / 255.0).abs() < 1e-9);
        assert!((g - 162.0 / 255.0).abs() < 1e-9);
        assert!((b - 247.0 / 255.0).abs() < 1e-9);
        assert_eq!(hex_rgb("bad"), (0.48, 0.64, 0.97));
    }
}
