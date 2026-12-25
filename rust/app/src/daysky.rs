//! daysky.rs: the sky above the terminal fills with the stars of the day.
//! One gtk4::Picture with a cairo-drawn texture; redraws only when data or size changes.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;

use crate::starmap;

const MAX_W: i32 = 2600;
const MAX_H: i32 = 1700;
const THROTTLE_MS: u64 = 400;
const NEWEST_COUNT: usize = 20;
const ALPHA_NEW: f64 = 0.30;
const ALPHA_OLD: f64 = 0.14;
const FAILED_RGB: [f64; 3] = [1.0, 0x8f as f64 / 255.0, 0x7a as f64 / 255.0];
const STAR_RGB: [f64; 3] = [0.85, 0.90, 1.0];
const RADIUS_SCALE: f64 = 0.55;
const RADIUS_MAX: f64 = 2.2;

pub struct DaySky {
    picture: gtk4::Picture,
    enabled: Cell<bool>,
    items: RefCell<Vec<crate::starview::Item>>,
    now: Cell<i64>,
    utc_offset: Cell<i64>,
    home: RefCell<String>,
    accent: RefCell<String>,
    newest: Cell<Option<(f64, f64)>>,
    stars: Cell<usize>,
    size: Cell<(i32, i32)>,
    draws: Cell<u64>,
    pending: Cell<bool>,
    last_draw: Cell<Instant>,
    last_size: Cell<(i32, i32)>,
    last_accent: RefCell<String>,
    last_items_len: Cell<usize>,
    last_now: Cell<i64>,
    last_off: Cell<i64>,
    last_home: RefCell<String>,
    me: RefCell<Weak<DaySky>>,
}

impl DaySky {
    pub fn new() -> Rc<Self> {
        let picture = gtk4::Picture::new();
        picture.set_can_target(false);
        picture.set_focusable(false);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_content_fit(gtk4::ContentFit::Fill);
        picture.set_visible(false);
        let sky = Rc::new_cyclic(|weak| DaySky {
            picture,
            enabled: Cell::new(true),
            items: RefCell::new(Vec::new()),
            now: Cell::new(0),
            utc_offset: Cell::new(0),
            home: RefCell::new(String::new()),
            accent: RefCell::new(String::new()),
            newest: Cell::new(None),
            stars: Cell::new(0),
            size: Cell::new((0, 0)),
            draws: Cell::new(0),
            pending: Cell::new(false),
            last_draw: Cell::new(Instant::now() - Duration::from_secs(10)),
            last_size: Cell::new((0, 0)),
            last_accent: RefCell::new(String::new()),
            last_items_len: Cell::new(0),
            last_now: Cell::new(0),
            last_off: Cell::new(0),
            last_home: RefCell::new(String::new()),
            me: RefCell::new(weak.clone()),
        });
        sky
    }

    pub fn widget(&self) -> &gtk4::Picture {
        &self.picture
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.set(on);
        self.picture.set_visible(on);
        if on {
            self.schedule_draw();
        }
    }

    pub fn set(
        &self,
        items: Vec<crate::starview::Item>,
        now: i64,
        utc_offset: i64,
        home: &str,
        accent: &str,
    ) {
        *self.items.borrow_mut() = items;
        self.now.set(now);
        self.utc_offset.set(utc_offset);
        *self.home.borrow_mut() = home.to_string();
        *self.accent.borrow_mut() = accent.to_string();
        self.schedule_draw();
    }

    pub fn newest(&self) -> Option<(f64, f64)> {
        self.newest.get()
    }

    pub fn state_line(&self) -> String {
        let (w, h) = self.size.get();
        format!(
            "DAYSKY on={} stars={} size={}x{} draws={}",
            self.enabled.get(),
            self.stars.get(),
            w,
            h,
            self.draws.get()
        )
    }

    fn schedule_draw(&self) {
        if !self.enabled.get() {
            return;
        }
        if self.pending.get() {
            return;
        }
        self.pending.set(true);
        let weak = self.me.borrow().clone();
        crate::timers::idle_add_local_once(move || {
            if let Some(s) = weak.upgrade() {
                let now = Instant::now();
                let elapsed = now.duration_since(s.last_draw.get());
                if elapsed < Duration::from_millis(THROTTLE_MS) {
                    let wait = Duration::from_millis(THROTTLE_MS) - elapsed;
                    let weak2 = s.me.borrow().clone();
                    crate::timers::timeout_add_local_once(wait, move || {
                        if let Some(s2) = weak2.upgrade() {
                            s2.pending.set(false);
                            s2.draw();
                        }
                    });
                } else {
                    s.pending.set(false);
                    s.draw();
                }
            }
        });
    }

    fn draw(self: &Rc<Self>) {
        if !self.enabled.get() {
            return;
        }
        let (w, h) = self.window_size();
        if w < 200 || h < 200 {
            return;
        }
        let items = self.items.borrow().clone();
        let now = self.now.get();
        let off = self.utc_offset.get();
        let home = self.home.borrow().clone();
        let accent = self.accent.borrow().clone();
        let refs: Vec<(i64, i64, i32, &str, &str)> = items
            .iter()
            .map(|(t, ms, exit, line, cwd)| (*t, *ms, *exit, line.as_str(), cwd.as_str()))
            .collect();
        let sky = starmap::layout(&refs, w as f64, h as f64, now, off, &home);
        let marks = marks(&sky);
        self.stars.set(sky.dots.len());
        self.size.set((w, h));
        let newest = sky.dots.last().map(|d| (d.x / w as f64, d.y / h as f64));
        self.newest.set(newest);
        let scale = self.scale_factor();
        let pw = ((w as f64) * scale).round() as i32;
        let ph = ((h as f64) * scale).round() as i32;
        let pw = pw.clamp(1, MAX_W);
        let ph = ph.clamp(1, MAX_H);
        let mut surface = match cairo::ImageSurface::create(cairo::Format::ARgb32, pw, ph) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("vaanam-rs: daysky surface: {}", e);
                return;
            }
        };
        {
            let cr = match cairo::Context::new(&surface) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("vaanam-rs: daysky context: {}", e);
                    return;
                }
            };
            cr.scale(scale, scale);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            cr.paint().ok();
            let accent_rgb = parse_hex(&accent);
            for (x, y, r, rgb, alpha) in &marks {
                let _ = cr.set_source_rgba(rgb[0], rgb[1], rgb[2], *alpha);
                let _ = cr.arc(*x, *y, *r, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                let halo = cairo::RadialGradient::new(*x, *y, 0.0, *x, *y, r * 4.0);
                halo.add_color_stop_rgba(0.0, rgb[0], rgb[1], rgb[2], alpha / 3.0);
                halo.add_color_stop_rgba(1.0, rgb[0], rgb[1], rgb[2], 0.0);
                let _ = cr.set_source(&halo);
                let _ = cr.arc(*x, *y, r * 4.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
            let _ = cr.set_source_rgba(accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.05);
            cr.set_line_width(0.6);
            for (a, b) in &sky.lines {
                if let (Some(da), Some(db)) = (sky.dots.get(*a), sky.dots.get(*b)) {
                    let _ = cr.move_to(da.x, da.y);
                    let _ = cr.line_to(db.x, db.y);
                    let _ = cr.stroke();
                }
            }
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = match surface.data() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("vaanam-rs: daysky data: {:?}", e);
                return;
            }
        };
        let bytes = glib::Bytes::from_owned(data.to_vec());
        drop(data);
        let texture = gdk::MemoryTexture::new(
            pw,
            ph,
            gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &bytes,
            stride,
        );
        self.picture.set_paintable(Some(&texture));
        self.picture.set_visible(true);
        self.draws.set(self.draws.get() + 1);
        self.last_draw.set(Instant::now());
        self.last_size.set((w, h));
        *self.last_accent.borrow_mut() = accent;
        self.last_items_len.set(items.len());
        self.last_now.set(now);
        self.last_off.set(off);
        *self.last_home.borrow_mut() = home;
    }

    fn window_size(&self) -> (i32, i32) {
        let w = self.picture.width();
        let h = self.picture.height();
        if w > 0 && h > 0 {
            return (w, h);
        }
        let root = self.picture.root();
        if let Some(r) = root {
            if let Some(win) = r.downcast_ref::<gtk4::Window>() {
                let w = win.width();
                let h = win.height();
                if w > 0 && h > 0 {
                    return (w, h);
                }
            }
        }
        (0, 0)
    }

    fn scale_factor(&self) -> f64 {
        self.picture
            .scale_factor()
            .max(1) as f64
    }
}

fn parse_hex(hex: &str) -> [f64; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() < 6 {
        return [1.0, 1.0, 1.0];
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255) as f64 / 255.0;
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255) as f64 / 255.0;
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255) as f64 / 255.0;
    [r, g, b]
}

/// Pure: turns a layout into drawing instructions with alpha.
pub fn marks(sky: &starmap::Sky2) -> Vec<(f64, f64, f64, [f64; 3], f64)> {
    let n = sky.dots.len();
    let newest_start = n.saturating_sub(NEWEST_COUNT);
    let mut out = Vec::with_capacity(n);
    for (i, d) in sky.dots.iter().enumerate() {
        let base = if i >= newest_start || newest_start == 0 {
            ALPHA_NEW
        } else {
            let t = (i as f64) / (newest_start as f64);
            ALPHA_OLD + (ALPHA_NEW - ALPHA_OLD) * t
        };
        let (rgb, alpha) = if d.failed {
            (FAILED_RGB, base * 0.8)
        } else {
            (STAR_RGB, base)
        };
        let r = (RADIUS_SCALE * d.r).min(RADIUS_MAX);
        out.push((d.x, d.y, r, rgb, alpha));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starmap::{Dot, Sky2};

    fn sky_with(dots: Vec<Dot>) -> Sky2 {
        Sky2 {
            dots,
            lines: Vec::new(),
            names: Vec::new(),
            hours: Vec::new(),
        }
    }

    fn dot(i: usize, failed: bool) -> Dot {
        Dot {
            i,
            x: 100.0 + i as f64,
            y: 200.0,
            r: 3.0,
            failed,
            glow: 1.0,
            group: 0,
        }
    }

    #[test]
    fn marks_alpha_range() {
        let mut dots = Vec::new();
        for i in 0..50 {
            dots.push(dot(i, false));
        }
        let m = marks(&sky_with(dots));
        assert_eq!(m.len(), 50);
        for (_, _, _, _, a) in &m {
            assert!(*a >= ALPHA_OLD - 1e-9 && *a <= ALPHA_NEW + 1e-9, "alpha {}", a);
        }
        // Newest 20 are at ALPHA_NEW.
        for (_, _, _, _, a) in m.iter().skip(30) {
            assert!((*a - ALPHA_NEW).abs() < 1e-9);
        }
        // Oldest is at ALPHA_OLD.
        assert!((m[0].4 - ALPHA_OLD).abs() < 1e-9);
    }

    #[test]
    fn marks_radius_limit() {
        let mut dots = Vec::new();
        for i in 0..10 {
            let mut d = dot(i, false);
            d.r = 10.0;
            dots.push(d);
        }
        let m = marks(&sky_with(dots));
        for (_, _, r, _, _) in &m {
            assert!(*r <= RADIUS_MAX + 1e-9, "radius {}", r);
            assert!((*r - RADIUS_MAX).abs() < 1e-9);
        }
    }

    #[test]
    fn marks_failed_color() {
        let dots = vec![dot(0, true), dot(1, false)];
        let m = marks(&sky_with(dots));
        assert_eq!(m[0].3, FAILED_RGB);
        assert_eq!(m[1].3, STAR_RGB);
        // Failed alpha is 0.8 of base.
        let base = if 0 >= 2usize.saturating_sub(NEWEST_COUNT) {
            ALPHA_NEW
        } else {
            ALPHA_OLD
        };
        assert!((m[0].4 - base * 0.8).abs() < 1e-9);
    }

    #[test]
    fn marks_empty() {
        assert!(marks(&sky_with(Vec::new())).is_empty());
    }
}
