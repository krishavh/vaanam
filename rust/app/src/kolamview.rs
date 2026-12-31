//! Kolam of the day: pure progress logic, cairo drawing and two GTK 4 views.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::prelude::*;

use crate::kolam::{self, Kolam, Stroke};
use crate::themes;

// ---- pure ----

const TAMIL_MONTHS: [&str; 12] = [
    "Chithirai",
    "Vaikasi",
    "Aani",
    "Aadi",
    "Aavani",
    "Purattasi",
    "Aippasi",
    "Karthigai",
    "Margazhi",
    "Thai",
    "Maasi",
    "Panguni",
];

const GREG_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn valid_date(y: i32, m: u32, d: u32) -> bool {
    if !(1..=12).contains(&m) || d == 0 {
        return false;
    }
    d <= days_in_month(y, m)
}

/// Working day of a unix time: the day starts at 04:00 local time (`off` = seconds east of UTC).
pub fn day_of(t: i64, off: i64) -> (i32, u32, u32) {
    let local = t + off;
    let shifted = local - 4 * 3600;
    let days = shifted.div_euclid(86400);
    civil_from_days(days)
}

/// The day `n` days before `d`.
pub fn day_before(d: (i32, u32, u32), n: i64) -> (i32, u32, u32) {
    let days = days_from_civil(d.0, d.1, d.2) - n;
    civil_from_days(days)
}

/// Goal for the day: median of the days with work, clamped to 30..160; 40 when fewer than 3 days.
pub fn goal(past: &[usize]) -> usize {
    let mut vals: Vec<usize> = past.iter().copied().filter(|&v| v > 0).collect();
    if vals.len() < 3 {
        return 40;
    }
    vals.sort_unstable();
    let n = vals.len();
    let med = if n % 2 == 1 {
        vals[n / 2]
    } else {
        (vals[n / 2 - 1] + vals[n / 2]) / 2
    };
    med.clamp(30, 160)
}

/// How far the line is drawn: 0 at no work, 1 at the goal, eased in between.
pub fn progress(n: usize, past: &[usize]) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let g = goal(past) as f64;
    let x = n as f64 / g;
    if x >= 1.0 {
        return 1.0;
    }
    let t = 1.0 - (1.0 - x).powf(1.25);
    t.clamp(0.0, 1.0)
}

fn tamil_starts(ty: i32) -> [(i32, u32, u32); 12] {
    [
        (ty, 4, 14),
        (ty, 5, 15),
        (ty, 6, 15),
        (ty, 7, 17),
        (ty, 8, 17),
        (ty, 9, 17),
        (ty, 10, 18),
        (ty, 11, 17),
        (ty, 12, 16),
        (ty + 1, 1, 15),
        (ty + 1, 2, 13),
        (ty + 1, 3, 14),
    ]
}

/// Tamil month name and day by the common solar rule table. May differ by one day in some years.
pub fn tamil_date(y: i32, m: u32, d: u32) -> Option<(&'static str, u32)> {
    if !valid_date(y, m, d) {
        return None;
    }
    let target = days_from_civil(y, m, d);
    let ty = if m > 4 || (m == 4 && d >= 14) {
        y
    } else {
        y - 1
    };
    let starts = tamil_starts(ty);
    let mut start_days = [0i64; 12];
    for i in 0..12 {
        let (sy, sm, sd) = starts[i];
        start_days[i] = days_from_civil(sy, sm, sd);
    }
    let next_start = days_from_civil(ty + 1, 4, 14);
    for i in 0..12 {
        let end = if i + 1 < 12 {
            start_days[i + 1]
        } else {
            next_start
        };
        if target >= start_days[i] && target < end {
            let day = (target - start_days[i] + 1) as u32;
            if day > 32 {
                return None;
            }
            return Some((TAMIL_MONTHS[i], day));
        }
    }
    None
}

/// Caption lines for the big view.
pub fn caption(d: (i32, u32, u32), dots: usize, lines: usize, t: f64) -> (String, String) {
    let month = GREG_MONTHS
        .get((d.1 as usize).saturating_sub(1))
        .copied()
        .unwrap_or("");
    let title = format!("Kolam of {} {}", d.2, month);
    let line_word = if lines == 1 {
        "one line".to_string()
    } else {
        format!("{} lines", lines)
    };
    let pct = (t.clamp(0.0, 1.0) * 100.0).round() as i32;
    let sub = format!("{} dots, {}, {} % drawn", dots, line_word, pct);
    (title, sub)
}

// ---- drawing ----

fn map_point(
    p: (f64, f64),
    bounds: (f64, f64, f64, f64),
    x: f64,
    y: f64,
    size: f64,
    pad: f64,
) -> (f64, f64) {
    let (min_x, min_y, max_x, max_y) = bounds;
    let w = (max_x - min_x).max(1e-9);
    let h = (max_y - min_y).max(1e-9);
    let inner = (size - 2.0 * pad).max(1.0);
    let scale = inner / w.max(h);
    let ox = x + pad + (inner - w * scale) / 2.0;
    let oy = y + pad + (inner - h * scale) / 2.0;
    (ox + (p.0 - min_x) * scale, oy + (p.1 - min_y) * scale)
}

fn stroke_path(cr: &cairo::Context, pts: &[(f64, f64)]) {
    if pts.len() < 2 {
        return;
    }
    cr.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        cr.line_to(p.0, p.1);
    }
}

/// Draw a kolam into the box x, y, size.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    cr: &cairo::Context,
    k: &Kolam,
    strokes: &[Stroke],
    t: f64,
    x: f64,
    y: f64,
    size: f64,
    line: [f64; 3],
    dot: [f64; 3],
    glow: [f64; 3],
) {
    let t = t.clamp(0.0, 1.0);
    let bounds = k.bounds();
    let pad = size * 0.08;

    // faint full line
    cr.set_line_width((size * 0.012).max(0.8));
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_line_cap(cairo::LineCap::Round);
    let _ = cr.set_source_rgba(line[0], line[1], line[2], 0.06);
    for s in strokes {
        let pts: Vec<(f64, f64)> = s
            .points
            .iter()
            .map(|&p| map_point(p, bounds, x, y, size, pad))
            .collect();
        stroke_path(cr, &pts);
        let _ = cr.stroke();
    }

    // drawn part
    let partial = kolam::partial(strokes, t);
    let bright = if t >= 1.0 { 1.0 } else { 0.9 };
    let core_w = (size * 0.012).max(0.8);
    let mid_w = core_w * 2.4;
    let wide_w = core_w * 4.2;

    for (pts_raw, _) in &partial {
        if pts_raw.len() < 2 {
            continue;
        }
        let pts: Vec<(f64, f64)> = pts_raw
            .iter()
            .map(|&p| map_point(p, bounds, x, y, size, pad))
            .collect();

        // wide glow
        cr.set_line_width(wide_w);
        let _ = cr.set_source_rgba(glow[0], glow[1], glow[2], 0.14 * bright);
        stroke_path(cr, &pts);
        let _ = cr.stroke();

        // middle glow
        cr.set_line_width(mid_w);
        let _ = cr.set_source_rgba(glow[0], glow[1], glow[2], 0.28 * bright);
        stroke_path(cr, &pts);
        let _ = cr.stroke();

        // core
        cr.set_line_width(core_w);
        let _ = cr.set_source_rgba(line[0], line[1], line[2], 0.95 * bright);
        stroke_path(cr, &pts);
        let _ = cr.stroke();
    }

    // moving point at the end
    if t < 1.0 {
        if let Some((pts_raw, _)) = partial.last() {
            if let Some(&last) = pts_raw.last() {
                let p = map_point(last, bounds, x, y, size, pad);
                let r = (size * 0.022).max(1.5);
                let _ = cr.set_source_rgba(glow[0], glow[1], glow[2], 0.35);
                cr.arc(p.0, p.1, r * 2.2, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                let _ = cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                cr.arc(p.0, p.1, r, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
        }
    }

    // dots
    let dot_r = (size * 0.011).max(1.0);
    let _ = cr.set_source_rgba(dot[0], dot[1], dot[2], 0.85);
    for &p in &k.dot_places() {
        let q = map_point(p, bounds, x, y, size, pad);
        cr.arc(q.0, q.1, dot_r, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }
}

// ---- texture helper ----

fn render_paintable(
    w: i32,
    h: i32,
    scale: i32,
    draw_fn: impl FnOnce(&cairo::Context, i32, i32),
) -> Option<gdk::Paintable> {
    if w < 1 || h < 1 || scale < 1 {
        return None;
    }
    let pw = w.checked_mul(scale)?;
    let ph = h.checked_mul(scale)?;
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, pw, ph).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        cr.scale(scale as f64, scale as f64);
        draw_fn(&cr, w, h);
    }
    surface.flush();
    let stride = surface.stride();
    let data = surface.data().ok()?;
    let bytes = glib::Bytes::from(data.as_ref());
    let tex = gdk::MemoryTexture::new(
        pw,
        ph,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        stride as usize,
    );
    let snap = gtk4::Snapshot::new();
    snap.append_texture(&tex, &graphene::Rect::new(0.0, 0.0, w as f32, h as f32));
    snap.to_paintable(Some(&graphene::Size::new(w as f32, h as f32)))
}

fn hex_to_f64(hex: &str) -> [f64; 3] {
    let c = themes::hex_rgb(hex);
    [c[0] as f64, c[1] as f64, c[2] as f64]
}

// ---- Medallion ----

pub struct Medallion {
    picture: gtk4::Picture,
    size: i32,
    day: Cell<(i32, u32, u32)>,
    target: Cell<f64>,
    shown: Cell<f64>,
    line: Cell<[f64; 3]>,
    dot: Cell<[f64; 3]>,
    glow: Cell<[f64; 3]>,
    click_cb: RefCell<Option<Rc<dyn Fn()>>>,
    complete_cb: RefCell<Option<Rc<dyn Fn()>>>,
    completed_day: Cell<Option<(i32, u32, u32)>>,
    first_set: Cell<bool>,
    timer: Cell<Option<glib::SourceId>>,
    kolam: RefCell<Option<Kolam>>,
    strokes: RefCell<Vec<Stroke>>,
    renders: Cell<u64>,
    self_weak: Weak<Medallion>,
}

impl Medallion {
    pub fn new(size: i32) -> Rc<Self> {
        let picture = gtk4::Picture::new();
        picture.set_can_shrink(false);
        picture.set_content_fit(gtk4::ContentFit::Fill);
        picture.set_size_request(size, size);
        picture.set_hexpand(false);
        picture.set_halign(gtk4::Align::Center);
        picture.set_valign(gtk4::Align::Center);

        let med = Rc::new_cyclic(|weak| Medallion {
            picture,
            size,
            day: Cell::new((1970, 1, 1)),
            target: Cell::new(0.0),
            shown: Cell::new(0.0),
            line: Cell::new([0.91, 0.93, 0.99]),
            dot: Cell::new([0.37, 0.92, 0.83]),
            glow: Cell::new([0.37, 0.92, 0.83]),
            click_cb: RefCell::new(None),
            complete_cb: RefCell::new(None),
            completed_day: Cell::new(None),
            first_set: Cell::new(true),
            timer: Cell::new(None),
            kolam: RefCell::new(None),
            strokes: RefCell::new(Vec::new()),
            renders: Cell::new(0),
            self_weak: weak.clone(),
        });

        let gesture = gtk4::GestureClick::new();
        gesture.set_button(1);
        let weak = Rc::downgrade(&med);
        gesture.connect_released(move |_, _, _, _| {
 crate::crash::guard("released", || {
            if let Some(m) = weak.upgrade() {
                let cb = m.click_cb.borrow().clone();
                if let Some(f) = cb {
                    f();
                }
            }
        });
});
        med.picture.add_controller(gesture);
        {
            let weak = Rc::downgrade(&med);
            crate::a11y::button(&med.picture, "Kolam of the day", move || {
                if let Some(m) = weak.upgrade() {
                    let cb = m.click_cb.borrow().clone();
                    if let Some(f) = cb {
                        f();
                    }
                }
            });
        }
        med
    }

    pub fn widget(&self) -> &gtk4::Picture {
        &self.picture
    }

    fn rebuild(&self) {
        let d = self.day.get();
        let k = kolam::of_day(d.0, d.1, d.2);
        let strokes = k.strokes(0.1);
        *self.kolam.borrow_mut() = Some(k);
        *self.strokes.borrow_mut() = strokes;
    }

    fn render(&self) {
        let k = self.kolam.borrow();
        let Some(k) = k.as_ref() else {
            return;
        };
        let strokes = self.strokes.borrow();
        let t = self.shown.get();
        let line = self.line.get();
        let dot = self.dot.get();
        let glow = self.glow.get();
        let size = self.size;
        let scale = self.picture.scale_factor().max(1);
        if let Some(p) = render_paintable(size, size, scale, move |cr, w, _h| {
            draw(cr, k, &strokes, t, 0.0, 0.0, w as f64, line, dot, glow);
        }) {
            self.picture.set_paintable(Some(&p));
            self.renders.set(self.renders.get() + 1);
        }
    }

    pub fn set_day(&self, d: (i32, u32, u32)) {
        if self.day.get() == d {
            return;
        }
        self.day.set(d);
        self.rebuild();
        self.render();
    }

    pub fn day(&self) -> (i32, u32, u32) {
        self.day.get()
    }

    pub fn set_progress(&self, t: f64) {
        let t = t.clamp(0.0, 1.0);
        if self.first_set.get() {
            self.first_set.set(false);
            self.target.set(t);
            self.shown.set(t);
            if t >= 1.0 {
                self.completed_day.set(Some(self.day.get()));
            }
            self.render();
            return;
        }
        if (t - self.target.get()).abs() < 1e-6 {
            return;
        }
        self.target.set(t);
        self.start_anim();
    }

    fn start_anim(&self) {
        if let Some(id) = self.timer.take() {
            id.stop();
        }
        let from = self.shown.get();
        let to = self.target.get();
        if (to - from).abs() < 1e-6 {
            return;
        }
        if crate::calm::still() {
            self.shown.set(to);
            self.render();
            if to >= 1.0 && self.completed_day.get() != Some(self.day.get()) {
                self.completed_day.set(Some(self.day.get()));
                let cb = self.complete_cb.borrow().clone();
                if let Some(f) = cb {
                    f();
                }
            }
            return;
        }
        let start = Instant::now();
        let weak = self.self_weak.clone();
        let id = crate::timers::timeout_add_local(Duration::from_millis(16), move || {
            let Some(m) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let p = (start.elapsed().as_secs_f64() / 0.9).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - p).powi(3);
            let v = from + (to - from) * e;
            m.shown.set(v);
            m.render();
            if p >= 1.0 {
                m.shown.set(to);
                m.render();
                m.timer.set(None);
                if to >= 1.0 && m.completed_day.get() != Some(m.day.get()) {
                    m.completed_day.set(Some(m.day.get()));
                    let cb = m.complete_cb.borrow().clone();
                    if let Some(f) = cb {
                        f();
                    }
                }
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        self.timer.set(Some(id));
    }

    pub fn set_colors(&self, line: &str, dot: &str, glow: &str) {
        self.line.set(hex_to_f64(line));
        self.dot.set(hex_to_f64(dot));
        self.glow.set(hex_to_f64(glow));
        self.render();
    }

    pub fn connect_clicked<F: Fn() + 'static>(&self, f: F) {
        *self.click_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_complete<F: Fn() + 'static>(&self, f: F) {
        *self.complete_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn state_line(&self) -> String {
        let d = self.day.get();
        let (dots, lines) = {
            let k = self.kolam.borrow();
            match k.as_ref() {
                Some(k) => (k.dots.len(), k.loops()),
                None => (0, 0),
            }
        };
        format!(
            "KOLAM day={:04}-{:02}-{:02} t={:.2} lines={} dots={}",
            d.0,
            d.1,
            d.2,
            self.shown.get(),
            lines,
            dots
        )
    }

}

impl Drop for Medallion {
    fn drop(&mut self) {
        if let Some(id) = self.timer.take() {
            id.stop();
        }
    }
}

// ---- KolamView ----

const CELL: i32 = 64;
const BIG: i32 = 520;
const DAYS: usize = 28;

struct CellWidgets {
    picture: gtk4::Picture,
    day: (i32, u32, u32),
    count: usize,
}

pub struct KolamView {
    root: gtk4::Box,
    big: gtk4::Picture,
    title: gtk4::Label,
    sub: gtk4::Label,
    tamil: gtk4::Label,
    grid: gtk4::Grid,
    cells: RefCell<Vec<CellWidgets>>,
    days: RefCell<Vec<((i32, u32, u32), usize)>>,
    past: RefCell<Vec<usize>>,
    cache: RefCell<Vec<Option<(Kolam, Vec<Stroke>)>>>,
    selected: Cell<usize>,
    today: Cell<(i32, u32, u32)>,
    open: Cell<bool>,
    line: Cell<[f64; 3]>,
    dot: Cell<[f64; 3]>,
    glow: Cell<[f64; 3]>,
    save_cb: RefCell<Option<Rc<dyn Fn((i32, u32, u32), f64, &str)>>>,
    closed_cb: RefCell<Option<Rc<dyn Fn()>>>,
    save_btn: gtk4::Button,
    svg_btn: gtk4::Button,
    close_btn: gtk4::Button,
    anim_t: Cell<f64>,
    anim_target: Cell<f64>,
    timer: Cell<Option<glib::SourceId>>,
    idle_id: Cell<Option<glib::SourceId>>,
    renders: Cell<u64>,
    self_weak: Weak<KolamView>,
}

impl KolamView {
    pub fn new() -> Rc<Self> {
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.add_css_class("kv-root");
        root.set_halign(gtk4::Align::Center);
        root.set_valign(gtk4::Align::Center);
        root.set_size_request(1080, 640);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "Kolam of the day");

        let provider = gtk4::CssProvider::new();
        crate::omarchy::style(&provider,
            ".kv-root { background: rgba(9,12,21,0.90); border-radius: 20px; \
             border: 1px solid rgba(255,255,255,0.10); padding: 20px; }\n\
             .kv-title { font-family: \"Ubuntu\", sans-serif; font-size: 15pt; \
             font-weight: 500; color: rgba(232,238,252,0.92); }\n\
             .kv-sub { font-family: \"Ubuntu\", sans-serif; font-size: 10pt; \
             color: rgba(232,238,252,0.55); }\n\
             .kv-tamil { font-family: \"Ubuntu\", sans-serif; font-size: 9pt; \
             color: rgba(94,234,212,0.85); letter-spacing: 1px; }\n\
             .kv-btn { font-family: \"Ubuntu\", sans-serif; font-size: 10pt; \
             color: rgba(232,238,252,0.85); background: transparent; \
             border: 1px solid rgba(255,255,255,0.12); border-radius: 8px; \
             padding: 6px 14px; }\n\
             .kv-btn:hover { background: rgba(255,255,255,0.08); }\n",
        );
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
            );
        }

        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 24);
        content.set_hexpand(true);
        content.set_vexpand(true);

        // left
        let left = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        left.set_hexpand(false);
        left.set_valign(gtk4::Align::Center);
        let big = gtk4::Picture::new();
        big.set_can_shrink(false);
        big.set_content_fit(gtk4::ContentFit::Fill);
        big.set_size_request(BIG, BIG);
        big.set_hexpand(false);
        big.set_halign(gtk4::Align::Center);
        crate::a11y::picture(&big, "Kolam of the day");
        left.append(&big);

        let title = gtk4::Label::new(Some(""));
        title.add_css_class("kv-title");
        title.set_halign(gtk4::Align::Center);
        left.append(&title);

        let sub = gtk4::Label::new(Some(""));
        sub.add_css_class("kv-sub");
        sub.set_halign(gtk4::Align::Center);
        left.append(&sub);

        let tamil = gtk4::Label::new(Some(""));
        tamil.add_css_class("kv-tamil");
        tamil.set_halign(gtk4::Align::Center);
        left.append(&tamil);
        content.append(&left);

        // right
        let right = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        right.set_hexpand(true);
        right.set_valign(gtk4::Align::Center);
        let grid = gtk4::Grid::new();
        grid.set_row_spacing(8);
        grid.set_column_spacing(8);
        grid.set_halign(gtk4::Align::Center);
        grid.set_valign(gtk4::Align::Center);
        right.append(&grid);

        let btns = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        btns.set_halign(gtk4::Align::Center);
        let save_btn = gtk4::Button::with_label("Save picture");
        save_btn.add_css_class("kv-btn");
        save_btn.add_css_class("vaanam-key-focus");
        crate::a11y::name(&save_btn, "Save picture");
        let svg_btn = gtk4::Button::with_label("SVG");
        svg_btn.add_css_class("kv-btn");
        svg_btn.add_css_class("vaanam-key-focus");
        crate::a11y::name(&svg_btn, "Save as SVG");
        let close_btn = gtk4::Button::with_label("Close");
        close_btn.add_css_class("kv-btn");
        close_btn.add_css_class("vaanam-key-focus");
        crate::a11y::name(&close_btn, "Close");
        btns.append(&save_btn);
        btns.append(&svg_btn);
        btns.append(&close_btn);
        right.append(&btns);
        content.append(&right);

        root.append(&content);
        root.set_visible(false);

        let view = Rc::new_cyclic(|weak| KolamView {
            root,
            big,
            title,
            sub,
            tamil,
            grid,
            cells: RefCell::new(Vec::new()),
            days: RefCell::new(Vec::new()),
            past: RefCell::new(Vec::new()),
            cache: RefCell::new(Vec::new()),
            selected: Cell::new(0),
            today: Cell::new((1970, 1, 1)),
            open: Cell::new(false),
            line: Cell::new([0.91, 0.93, 0.99]),
            dot: Cell::new([0.37, 0.92, 0.83]),
            glow: Cell::new([0.37, 0.92, 0.83]),
            save_cb: RefCell::new(None),
            closed_cb: RefCell::new(None),
            save_btn: save_btn.clone(),
            svg_btn: svg_btn.clone(),
            close_btn: close_btn.clone(),
            anim_t: Cell::new(0.0),
            anim_target: Cell::new(0.0),
            timer: Cell::new(None),
            idle_id: Cell::new(None),
            renders: Cell::new(0),
            self_weak: weak.clone(),
        });

        {
            let weak = Rc::downgrade(&view);
            save_btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(v) = weak.upgrade() {
                    v.save("png");
                }
            });
});
        }
        {
            let weak = Rc::downgrade(&view);
            svg_btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(v) = weak.upgrade() {
                    v.save("svg");
                }
            });
});
        }
        {
            let weak = Rc::downgrade(&view);
            close_btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(v) = weak.upgrade() {
                    v.close();
                }
            });
});
        }

        view
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    fn save(&self, fmt: &str) {
        let idx = self.selected.get();
        let day = self
            .days
            .borrow()
            .get(idx)
            .map(|(d, _)| *d)
            .unwrap_or(self.today.get());
        let t = self.anim_target.get();
        let cb = self.save_cb.borrow().clone();
        if let Some(f) = cb {
            f(day, t, fmt);
        }
    }

    fn ensure_kolam(&self, idx: usize) -> Option<(Kolam, Vec<Stroke>)> {
        let mut cache = self.cache.borrow_mut();
        if cache.len() <= idx {
            cache.resize_with(idx + 1, || None);
        }
        if cache[idx].is_none() {
            let day = {
                let days = self.days.borrow();
                days.get(idx).map(|(d, _)| *d)?
            };
            let k = kolam::of_day(day.0, day.1, day.2);
            let strokes = k.strokes(0.05);
            cache[idx] = Some((k, strokes));
        }
        cache[idx].clone()
    }

    fn render_big(&self) {
        let idx = self.selected.get();
        let Some((k, strokes)) = self.ensure_kolam(idx) else {
            return;
        };
        let t = self.anim_t.get();
        let line = self.line.get();
        let dot = self.dot.get();
        let glow = self.glow.get();
        let (dots, lines) = (k.dots.len(), k.loops());
        let scale = self.big.scale_factor().max(1);
        if let Some(p) = render_paintable(BIG, BIG, scale, move |cr, w, _h| {
            draw(cr, &k, &strokes, t, 0.0, 0.0, w as f64, line, dot, glow);
        }) {
            self.big.set_paintable(Some(&p));
            self.renders.set(self.renders.get() + 1);
        }
        let day = self
            .days
            .borrow()
            .get(idx)
            .map(|(d, _)| *d)
            .unwrap_or(self.today.get());
        let (title, sub) = caption(day, dots, lines, t);
        self.title.set_text(&title);
        self.sub.set_text(&sub);
        crate::a11y::name(&self.big, &format!("{} {}", title, sub));
        if let Some((name, num)) = tamil_date(day.0, day.1, day.2) {
            self.tamil.set_text(&format!("{} {}", name, num));
        } else {
            self.tamil.set_text("");
        }
    }

    fn render_cell(&self, idx: usize) {
        let cells = self.cells.borrow();
        let Some(cell) = cells.get(idx) else {
            return;
        };
        let Some((k, strokes)) = self.ensure_kolam(idx) else {
            return;
        };
        let past = self.past.borrow().clone();
        let t = progress(cell.count, &past);
        let line = self.line.get();
        let dot = self.dot.get();
        let glow = self.glow.get();
        let is_today = cell.day == self.today.get();
        let is_sel = idx == self.selected.get();
        let scale = cell.picture.scale_factor().max(1);
        if let Some(p) = render_paintable(CELL, CELL, scale, move |cr, w, h| {
            draw(cr, &k, &strokes, t, 0.0, 0.0, w as f64, line, dot, glow);
            if is_today || is_sel {
                let cx = w as f64 / 2.0;
                let cy = h as f64 / 2.0;
                let r = w as f64 / 2.0 - 2.0;
                cr.set_line_width(if is_sel { 2.0 } else { 1.2 });
                let a = if is_sel { 0.75 } else { 0.45 };
                let _ = cr.set_source_rgba(glow[0], glow[1], glow[2], a);
                cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            }
        }) {
            cell.picture.set_paintable(Some(&p));
            self.renders.set(self.renders.get() + 1);
        }
    }

    fn select(&self, idx: usize) {
        let len = self.days.borrow().len();
        if len == 0 {
            return;
        }
        let idx = idx.min(len - 1);
        let old = self.selected.get();
        if old == idx {
            return;
        }
        self.selected.set(idx);
        self.render_cell(old);
        self.render_cell(idx);
        {
            let cells = self.cells.borrow();
            if let Some(c) = cells.get(old) {
                crate::a11y::chosen(&c.picture, false);
            }
            if let Some(c) = cells.get(idx) {
                crate::a11y::chosen(&c.picture, true);
            }
        }
        self.start_big_anim();
        self.say_selected();
    }

    fn focus_cell(&self) {
        let cells = self.cells.borrow();
        if cells.is_empty() {
            return;
        }
        let today = self.today.get();
        let idx = self.selected.get();
        let target = match cells.get(idx) {
            Some(c) if c.day == today => idx,
            _ => match cells.iter().position(|c| c.day == today) {
                Some(i) => i,
                None => 0,
            },
        };
        if let Some(c) = cells.get(target) {
            c.picture.grab_focus();
        }
    }

    fn say_selected(&self) {
        let idx = self.selected.get();
        let day = self
            .days
            .borrow()
            .get(idx)
            .map(|(d, _)| *d)
            .unwrap_or(self.today.get());
        let count = self
            .days
            .borrow()
            .get(idx)
            .map(|(_, c)| *c)
            .unwrap_or(0);
        let past = self.past.borrow().clone();
        let t = progress(count, &past);
        let (title, sub) = caption(day, 0, 0, t);
        crate::a11y::say(&self.root, &format!("{} {}", title, sub), false);
    }

    fn start_big_anim(&self) {
        if let Some(id) = self.timer.take() {
            id.stop();
        }
        let idx = self.selected.get();
        let count = self
            .days
            .borrow()
            .get(idx)
            .map(|(_, c)| *c)
            .unwrap_or(0);
        let past = self.past.borrow().clone();
        let target = progress(count, &past);
        self.anim_target.set(target);
        if crate::calm::still() {
            self.anim_t.set(target);
            self.render_big();
            return;
        }
        self.anim_t.set(0.0);
        self.render_big();
        let start = Instant::now();
        let weak = self.self_weak.clone();
        let id = crate::timers::timeout_add_local(Duration::from_millis(16), move || {
            let Some(v) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let p = (start.elapsed().as_secs_f64() / 6.0).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - p).powi(2);
            let t = target * e;
            v.anim_t.set(t);
            v.render_big();
            if p >= 1.0 {
                v.anim_t.set(target);
                v.render_big();
                v.timer.set(None);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        self.timer.set(Some(id));
    }

    pub fn open(
        self: &Rc<Self>,
        today: (i32, u32, u32),
        counts: Vec<((i32, u32, u32), usize)>,
        win_w: i32,
        win_h: i32,
    ) {
        self.today.set(today);
        let mut days = Vec::with_capacity(DAYS);
        for i in 0..DAYS {
            let d = day_before(today, i as i64);
            let c = counts.get(i).map(|(_, c)| *c).unwrap_or(0);
            days.push((d, c));
        }
        let past: Vec<usize> = days.iter().map(|(_, c)| *c).collect();
        *self.days.borrow_mut() = days;
        *self.past.borrow_mut() = past;
        *self.cache.borrow_mut() = vec![None; DAYS];
        self.selected.set(0);
        self.open.set(true);

        // rebuild grid
        {
            let mut child = self.grid.first_child();
            while let Some(c) = child {
                let next = c.next_sibling();
                self.grid.remove(&c);
                child = next;
            }
        }
        {
            let mut cells = self.cells.borrow_mut();
            cells.clear();
            let days_ref = self.days.borrow();
            for i in 0..DAYS {
                let (day, count) = days_ref[i];
                let pic = gtk4::Picture::new();
                pic.set_can_shrink(false);
                pic.set_content_fit(gtk4::ContentFit::Fill);
                pic.set_size_request(CELL, CELL);
                pic.set_hexpand(false);
                pic.set_halign(gtk4::Align::Center);
                pic.set_valign(gtk4::Align::Center);
                let col = 6 - (i % 7) as i32;
                let row = 3 - (i / 7) as i32;
                self.grid.attach(&pic, col, row, 1, 1);
                pic.set_focusable(true);
                pic.set_focus_on_click(false);
                pic.add_css_class("vaanam-key-focus");
                let gesture = gtk4::GestureClick::new();
                gesture.set_button(1);
                let weak = Rc::downgrade(self);
                gesture.connect_released(move |_, _, _, _| {
 crate::crash::guard("released", || {
                    if let Some(v) = weak.upgrade() {
                        v.select(i);
                    }
                });
});
                pic.add_controller(gesture);
                crate::a11y::part(&pic, gtk4::AccessibleRole::ListItem, &format!("{:04}-{:02}-{:02}", day.0, day.1, day.2));
                crate::a11y::chosen(&pic, i == 0);
                crate::a11y::place(&pic, i + 1, DAYS);
                cells.push(CellWidgets {
                    picture: pic,
                    day,
                    count,
                });
            }
        }

        let w = (win_w - 80).clamp(760, 1120);
        let h = (win_h - 80).clamp(520, 680);
        self.root.set_size_request(w, h);
        self.root.set_visible(true);
        self.focus_cell();

        // big first, then calendar in idle portions
        self.start_big_anim();
        if let Some(id) = self.idle_id.take() {
            id.stop();
        }
        let weak = Rc::downgrade(self);
        let mut next = 0usize;
        let id = crate::timers::idle_add_local(move || {
            let Some(v) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !v.open.get() {
                return glib::ControlFlow::Break;
            }
            let mut done = 0;
            while next < DAYS && done < 4 {
                v.render_cell(next);
                next += 1;
                done += 1;
            }
            if next >= DAYS {
                v.idle_id.set(None);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        self.idle_id.set(Some(id));
    }

    pub fn close(&self) {
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        self.root.set_visible(false);
        if let Some(id) = self.timer.take() {
            id.stop();
        }
        if let Some(id) = self.idle_id.take() {
            id.stop();
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn key(&self, name: &str) -> bool {
        if !self.open.get() {
            return false;
        }
        let len = self.days.borrow().len();
        if len == 0 {
            return false;
        }
        let cur = self.selected.get().min(len - 1);
        let col = 6 - (cur % 7) as i32;
        let row = 3 - (cur / 7) as i32;
        match name {
            "Tab" => {
                if self.save_btn.has_focus() {
                    self.svg_btn.grab_focus();
                } else if self.svg_btn.has_focus() {
                    self.close_btn.grab_focus();
                } else if self.close_btn.has_focus() {
                    self.save_btn.grab_focus();
                } else {
                    self.save_btn.grab_focus();
                }
                true
            }
            "ISO_Left_Tab" => {
                if self.save_btn.has_focus() {
                    self.close_btn.grab_focus();
                } else if self.svg_btn.has_focus() {
                    self.save_btn.grab_focus();
                } else if self.close_btn.has_focus() {
                    self.svg_btn.grab_focus();
                } else {
                    self.close_btn.grab_focus();
                }
                true
            }
            "Return" | "Enter" | "space" | "Space" => {
                if self.save_btn.has_focus() {
                    self.save_btn.emit_clicked();
                    true
                } else if self.svg_btn.has_focus() {
                    self.svg_btn.emit_clicked();
                    true
                } else if self.close_btn.has_focus() {
                    self.close_btn.emit_clicked();
                    true
                } else {
                    self.start_big_anim();
                    true
                }
            }
            "Left" => {
                if col > 0 && cur + 1 < len {
                    self.select(cur + 1);
                }
                self.focus_cell();
                true
            }
            "Right" => {
                if col < 6 && cur > 0 {
                    self.select(cur - 1);
                }
                self.focus_cell();
                true
            }
            "Up" => {
                if row > 0 && cur + 7 < len {
                    self.select(cur + 7);
                }
                self.focus_cell();
                true
            }
            "Down" => {
                if row < 3 && cur >= 7 {
                    self.select(cur - 7);
                }
                self.focus_cell();
                true
            }
            "s" | "S" => {
                self.save("png");
                true
            }
            "Escape" | "Esc" => {
                self.close();
                true
            }
            _ => false,
        }
    }

    pub fn set_colors(&self, line: &str, dot: &str, glow: &str) {
        self.line.set(hex_to_f64(line));
        self.dot.set(hex_to_f64(dot));
        self.glow.set(hex_to_f64(glow));
        if self.open.get() {
            self.render_big();
            for i in 0..self.cells.borrow().len() {
                self.render_cell(i);
            }
        }
    }

    pub fn connect_save<F: Fn((i32, u32, u32), f64, &str) + 'static>(&self, f: F) {
        *self.save_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn state_line(&self) -> String {
        let idx = self.selected.get();
        let day = self
            .days
            .borrow()
            .get(idx)
            .map(|(d, _)| *d)
            .unwrap_or(self.today.get());
        format!(
            "KOLAMVIEW open={} day={:04}-{:02}-{:02} t={:.2} sel={} days={}",
            if self.open.get() { 1 } else { 0 },
            day.0,
            day.1,
            day.2,
            self.anim_target.get(),
            idx,
            self.days.borrow().len()
        )
    }

}

impl Drop for KolamView {
    fn drop(&mut self) {
        if let Some(id) = self.timer.take() {
            id.stop();
        }
        if let Some(id) = self.idle_id.take() {
            id.stop();
        }
    }
}

// ---- tests ----

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_fewer_than_three() {
        assert_eq!(goal(&[]), 40);
        assert_eq!(goal(&[0, 0, 0]), 40);
        assert_eq!(goal(&[10, 0, 0]), 40);
        assert_eq!(goal(&[10, 20, 0]), 40);
    }

    #[test]
    fn goal_median_and_clamp() {
        // goal() clamps the median to 30..160, so a median below 30 comes back
        // as 30. The old rows expected the raw medians 3 and 25, which the
        // function never returns.
        assert_eq!(goal(&[10, 20, 30]), 30);
        assert_eq!(goal(&[100, 100, 100]), 100);
        assert_eq!(goal(&[200, 200, 200]), 160);
        assert_eq!(goal(&[1, 2, 3, 4]), 30);
        assert_eq!(goal(&[10, 20, 30, 40]), 30);
        // even count, median inside the clamp range
        assert_eq!(goal(&[40, 50, 60, 70]), 55);
        assert_eq!(goal(&[40, 50, 60]), 50);
    }

    #[test]
    fn progress_zero_and_full() {
        assert_eq!(progress(0, &[10, 20, 30]), 0.0);
        assert_eq!(progress(30, &[10, 20, 30]), 1.0);
        assert_eq!(progress(100, &[10, 20, 30]), 1.0);
    }

    #[test]
    fn progress_monotonic() {
        let past = [10, 20, 30];
        let a = progress(5, &past);
        let b = progress(10, &past);
        let c = progress(20, &past);
        assert!(a > 0.0 && a < b && b < c && c < 1.0);
    }

    #[test]
    fn progress_easing_formula() {
        let past = [10, 20, 30];
        let x: f64 = 15.0 / 30.0;
        let want = 1.0 - (1.0 - x).powf(1.25);
        assert!((progress(15, &past) - want).abs() < 1e-9);
    }

    #[test]
    fn day_of_boundary() {
        // 2026-12-22 03:59:59 UTC+0 is still the 21st
        let t = days_from_civil(2026, 12, 22) * 86400 + 3 * 3600 + 59 * 60 + 59;
        assert_eq!(day_of(t, 0), (2026, 12, 21));
        let t2 = days_from_civil(2026, 12, 22) * 86400 + 4 * 3600;
        assert_eq!(day_of(t2, 0), (2026, 12, 22));
    }

    #[test]
    fn day_of_offset() {
        let t = days_from_civil(2026, 12, 22) * 86400 + 4 * 3600;
        assert_eq!(day_of(t, 19800), (2026, 12, 22));
        assert_eq!(day_of(t, -3600), (2026, 12, 21));
    }

    #[test]
    fn day_before_crosses_month_and_year() {
        assert_eq!(day_before((2026, 12, 22), 1), (2026, 12, 21));
        assert_eq!(day_before((2027, 1, 1), 1), (2026, 12, 31));
        assert_eq!(day_before((2026, 3, 1), 1), (2026, 2, 28));
        assert_eq!(day_before((2028, 3, 1), 1), (2028, 2, 29));
    }

    #[test]
    fn tamil_date_margazhi() {
        assert_eq!(tamil_date(2026, 12, 22), Some(("Margazhi", 7)));
        assert_eq!(tamil_date(2026, 12, 16), Some(("Margazhi", 1)));
        // Margazhi starts on 16 December and Thai on 15 January, so 14 January
        // is the 30th day of Margazhi (16 Dec = 1, 14 Jan = 30).
        assert_eq!(tamil_date(2027, 1, 14), Some(("Margazhi", 30)));
    }

    #[test]
    fn tamil_date_thai() {
        assert_eq!(tamil_date(2027, 1, 15), Some(("Thai", 1)));
        // Thai starts on 15 January and Maasi on 13 February, so 12 February
        // is the 29th day of Thai (15 Jan = 1, 12 Feb = 29).
        assert_eq!(tamil_date(2027, 2, 12), Some(("Thai", 29)));
    }

    #[test]
    fn tamil_date_chithirai() {
        assert_eq!(tamil_date(2027, 4, 14), Some(("Chithirai", 1)));
        // Chithirai starts on 14 April and Vaikasi on 15 May, so 14 May is the
        // 31st day of Chithirai (14 Apr = 1, 14 May = 31).
        assert_eq!(tamil_date(2027, 5, 14), Some(("Chithirai", 31)));
        assert_eq!(tamil_date(2027, 5, 15), Some(("Vaikasi", 1)));
    }

    #[test]
    fn tamil_date_invalid() {
        assert_eq!(tamil_date(2026, 13, 1), None);
        assert_eq!(tamil_date(2026, 2, 30), None);
        assert_eq!(tamil_date(2026, 0, 1), None);
    }

    #[test]
    fn caption_format() {
        let (t, s) = caption((2026, 12, 22), 41, 1, 0.63);
        assert_eq!(t, "Kolam of 22 December");
        assert_eq!(s, "41 dots, one line, 63 % drawn");
    }

    #[test]
    fn caption_plural_and_full() {
        let (_, s) = caption((2026, 12, 22), 41, 2, 1.0);
        assert_eq!(s, "41 dots, 2 lines, 100 % drawn");
    }

    #[test]
    fn draw_half_vs_full() {
        let k = kolam::of_day(2026, 12, 22);
        let strokes = k.strokes(0.1);
        let mut s1 = cairo::ImageSurface::create(cairo::Format::ARgb32, 128, 128).unwrap();
        {
            let cr = cairo::Context::new(&s1).unwrap();
            draw(&cr, &k, &strokes, 0.5, 0.0, 0.0, 128.0, [1.0, 1.0, 1.0], [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]);
        }
        s1.flush();
        let d1 = s1.data().unwrap();
        let mut bright1 = 0usize;
        for &b in d1.iter() {
            if b > 40 {
                bright1 += 1;
            }
        }
        let mut s2 = cairo::ImageSurface::create(cairo::Format::ARgb32, 128, 128).unwrap();
        {
            let cr = cairo::Context::new(&s2).unwrap();
            draw(&cr, &k, &strokes, 1.0, 0.0, 0.0, 128.0, [1.0, 1.0, 1.0], [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]);
        }
        s2.flush();
        let d2 = s2.data().unwrap();
        let mut bright2 = 0usize;
        for &b in d2.iter() {
            if b > 40 {
                bright2 += 1;
            }
        }
        assert!(bright1 > 0);
        assert!(bright2 > bright1);
    }
}
