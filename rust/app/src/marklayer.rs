//! Marks over the text of one terminal (GTK 4): search hits, selection, cursor,
//! right-edge ticks and one small sign. Drawn into a Snapshot only when
//! something changes, then shown in a Picture so the animated sky stays cheap.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::gdk;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::prelude::*;
use gtk4::{Align, ContentFit, CssProvider, Label, Overflow, Overlay, Picture, Snapshot};

const FALLBACK_ACCENT: &str = "#7aa2f7";
const HIT_ALPHA: f32 = 0.24;
const CURRENT_FILL_ALPHA: f32 = 0.16;
const CURRENT_FRAME_ALPHA: f32 = 0.95;
const CURRENT_FRAME_WIDTH: f64 = 2.0;
const CURSOR_FILL_ALPHA: f32 = 0.35;
const CURSOR_FRAME_ALPHA: f32 = 0.85;
const CURSOR_FRAME_WIDTH: f64 = 1.5;
const SIGN_CSS: &str = ".marks-sign {\n\
    background-image: none; background-color: rgba(10, 13, 23, 0.90);\n\
    color: #e6e6e6;\n\
    font-size: 12px;\n\
    padding: 4px 10px;\n\
    border-radius: 12px;\n\
    border: 1px solid rgba(255, 255, 255, 0.12);\n\
    font-feature-settings: \"tnum\";\n\
}\n";

thread_local! {
    static SIGN_PROVIDER: RefCell<Option<CssProvider>> = const { RefCell::new(None) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Hit,
    Current,
    Select,
    Cursor,
}

/// Columns [from, to) of one row of the text; rows count as in the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub row: i64,
    pub from: usize,
    pub to: usize,
    pub tone: Tone,
}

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

fn accent_rgb(hex: &str) -> (f32, f32, f32) {
    let (r, g, b) = hex_to_rgb(hex).unwrap_or((122, 162, 247));
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

fn rgba(rgb: (f32, f32, f32), alpha: f32) -> gdk::RGBA {
    gdk::RGBA::new(rgb.0, rgb.1, rgb.2, alpha)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, w as f32, h as f32)
}

/// The four rectangles of a frame of width `t` around a span at (x, y, w, h).
fn frame_rects(x: f64, y: f64, w: f64, h: f64, t: f64) -> [(f64, f64, f64, f64); 4] {
    [
        (x, y, w, t),
        (x, y + h - t, w, t),
        (x, y, t, h),
        (x + w - t, y, t, h),
    ]
}

fn ensure_sign_provider() {
    SIGN_PROVIDER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_some() {
            return;
        }
        let provider = CssProvider::new();
        crate::omarchy::style(&provider, SIGN_CSS);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        *slot = Some(provider);
    });
}

/// x, y, width, height of a span in pixels; None when it is empty or fully outside of 0..height.
pub fn place(s: &Span, cw: f64, ch: f64, top: f64, height: f64) -> Option<(f64, f64, f64, f64)> {
    if s.to <= s.from || cw <= 0.0 || ch <= 0.0 || height <= 0.0 {
        return None;
    }
    let y = (s.row as f64 - top) * ch;
    if y + ch <= 0.0 || y >= height {
        return None;
    }
    let x = s.from as f64 * cw;
    let w = (s.to - s.from) as f64 * cw;
    if w <= 0.0 {
        return None;
    }
    Some((x, y, w, ch))
}

pub struct MarkLayer {
    root: Overlay,
    picture: Picture,
    sign_label: Label,
    spans: RefCell<Vec<Span>>,
    ticks: RefCell<Vec<usize>>,
    cw: Cell<f64>,
    ch: Cell<f64>,
    top: Cell<f64>,
    accent: RefCell<String>,
    retry: Cell<u8>,
    sign_text: RefCell<String>,
    me: Weak<MarkLayer>,
}

impl MarkLayer {
    pub fn new() -> Rc<MarkLayer> {
        ensure_sign_provider();

        let root = Overlay::new();
        root.set_halign(Align::Fill);
        root.set_valign(Align::Fill);
        root.set_can_target(false);
        root.set_can_focus(false);
        root.set_overflow(Overflow::Hidden);

        let picture = Picture::new();
        picture.set_halign(Align::Fill);
        picture.set_valign(Align::Fill);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_can_target(false);
        picture.set_can_focus(false);
        picture.set_can_shrink(true);
        picture.set_content_fit(ContentFit::Fill);
        crate::a11y::silent(&picture);

        let sign_label = Label::new(None);
        sign_label.add_css_class("marks-sign");
        sign_label.set_halign(Align::End);
        sign_label.set_valign(Align::End);
        sign_label.set_margin_end(14);
        sign_label.set_margin_bottom(10);
        sign_label.set_can_target(false);
        sign_label.set_can_focus(false);
        sign_label.set_visible(false);

        root.set_child(Some(&picture));
        root.add_overlay(&sign_label);

        Rc::new_cyclic(|me| MarkLayer {
            root,
            picture,
            sign_label,
            spans: RefCell::new(Vec::new()),
            ticks: RefCell::new(Vec::new()),
            cw: Cell::new(8.0),
            ch: Cell::new(16.0),
            top: Cell::new(0.0),
            accent: RefCell::new(FALLBACK_ACCENT.to_string()),
            retry: Cell::new(0),
            sign_text: RefCell::new(String::new()),
            me: me.clone(),
        })
    }

    pub fn widget(&self) -> &Overlay {
        &self.root
    }

    pub fn set_accent(&self, hex: &str) {
        let clean = if hex_to_rgb(hex).is_some() {
            hex.trim().trim_start_matches('#').to_string()
        } else {
            FALLBACK_ACCENT.trim_start_matches('#').to_string()
        };
        *self.accent.borrow_mut() = format!("#{}", clean);
        self.redraw();
    }

    /// cw, ch: size of a cell; top: the first row on the screen, can be a fraction (smooth scrolling).
    pub fn show(&self, spans: Vec<Span>, ticks: Vec<usize>, cw: f64, ch: f64, top: f64) {
        *self.spans.borrow_mut() = spans;
        *self.ticks.borrow_mut() = ticks;
        self.cw.set(cw);
        self.ch.set(ch);
        self.top.set(top);
        self.redraw();
    }

    /// The small sign at the bottom right; None hides it.
    pub fn set_sign(&self, text: Option<&str>) {
        match text {
            Some(t) if !t.is_empty() => {
                *self.sign_text.borrow_mut() = t.to_string();
                self.sign_label.set_text(t);
                self.sign_label.set_visible(true);
            }
            _ => {
                self.sign_text.borrow_mut().clear();
                self.sign_label.set_visible(false);
            }
        }
    }

    pub fn clear(&self) {
        self.spans.borrow_mut().clear();
        self.ticks.borrow_mut().clear();
        self.sign_text.borrow_mut().clear();
        self.sign_label.set_visible(false);
        self.redraw();
    }

    pub fn counts(&self) -> (usize, usize, usize, bool) {
        let spans = self.spans.borrow();
        let mut hits = 0usize;
        let mut selects = 0usize;
        let mut cursor = false;
        for s in spans.iter() {
            match s.tone {
                Tone::Hit | Tone::Current => hits += 1,
                Tone::Select => selects += 1,
                Tone::Cursor => cursor = true,
            }
        }
        let ticks = self.ticks.borrow().len();
        (hits, selects, ticks, cursor)
    }

    pub fn sign(&self) -> String {
        self.sign_text.borrow().clone()
    }

    fn redraw(&self) {
        let w = self.root.width();
        let h = self.root.height();
        if w <= 0 || h <= 0 {
            self.schedule_retry();
            return;
        }
        self.retry.set(0);
        self.paint(w, h);
    }

    fn schedule_retry(&self) {
        let tries = self.retry.get();
        if tries >= 5 {
            return;
        }
        self.retry.set(tries + 1);
        let weak: Weak<MarkLayer> = self.me.clone();
        crate::timers::idle_add_local_once(move || {
            if let Some(layer) = weak.upgrade() {
                let w = layer.root.width();
                let h = layer.root.height();
                if w > 0 && h > 0 {
                    layer.retry.set(0);
                    layer.paint(w, h);
                } else {
                    layer.schedule_retry();
                }
            }
        });
    }

    fn paint(&self, w: i32, h: i32) {
        let accent = accent_rgb(&self.accent.borrow());
        let cw = self.cw.get();
        let ch = self.ch.get();
        let top = self.top.get();
        let height = h as f64;

        let snapshot = Snapshot::new();

        // Select first: no rounding, so rows join.
        {
            let spans = self.spans.borrow();
            for s in spans.iter() {
                if s.tone != Tone::Select {
                    continue;
                }
                if let Some((x, y, sw, sh)) = place(s, cw, ch, top, height) {
                    let r = rect(x, y, sw, sh);
                    snapshot.append_color(&rgba(accent, 0.30), &r);
                }
            }
        }

        // Hit: rounded 3 px, no frame.
        {
            let spans = self.spans.borrow();
            for s in spans.iter() {
                if s.tone != Tone::Hit {
                    continue;
                }
                if let Some((x, y, sw, sh)) = place(s, cw, ch, top, height) {
                    let r = rect(x, y, sw, sh);
                    let rr = gsk::RoundedRect::from_rect(r.clone(), 3.0);
                    snapshot.push_rounded_clip(&rr);
                    snapshot.append_color(&rgba(accent, HIT_ALPHA), &r);
                    snapshot.pop();
                }
            }
        }

        // Current: a light fill and a frame, so the text keeps its own colour.
        {
            let spans = self.spans.borrow();
            for s in spans.iter() {
                if s.tone != Tone::Current {
                    continue;
                }
                if let Some((x, y, sw, sh)) = place(s, cw, ch, top, height) {
                    let r = rect(x, y, sw, sh);
                    snapshot.append_color(&rgba(accent, CURRENT_FILL_ALPHA), &r);
                    let frame = rgba(accent, CURRENT_FRAME_ALPHA);
                    for (fx, fy, fw, fh) in frame_rects(x, y, sw, sh, CURRENT_FRAME_WIDTH) {
                        snapshot.append_color(&frame, &rect(fx, fy, fw, fh));
                    }
                }
            }
        }

        // Cursor: 1.5 px frame plus a 0.35 fill.
        {
            let spans = self.spans.borrow();
            for s in spans.iter() {
                if s.tone != Tone::Cursor {
                    continue;
                }
                if let Some((x, y, sw, sh)) = place(s, cw, ch, top, height) {
                    let r = rect(x, y, sw, sh);
                    snapshot.append_color(&rgba(accent, CURSOR_FILL_ALPHA), &r);
                    let frame = rgba(accent, CURSOR_FRAME_ALPHA);
                    for (fx, fy, fw, fh) in frame_rects(x, y, sw, sh, CURSOR_FRAME_WIDTH) {
                        snapshot.append_color(&frame, &rect(fx, fy, fw, fh));
                    }
                }
            }
        }

        // Ticks at the right edge; already pixels from the top of the window.
        {
            let ticks = self.ticks.borrow();
            let tick_color = rgba(accent, 0.55);
            let tx = (w as f64 - 3.0).max(0.0);
            for &tick in ticks.iter() {
                let ty = tick as f64;
                snapshot.append_color(&tick_color, &rect(tx, ty, 3.0, 2.0));
            }
        }

        let size = graphene::Size::new(w as f32, h as f32);
        let paintable = snapshot.to_paintable(Some(&size));
        self.picture.set_paintable(paintable.as_ref());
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
        assert_eq!(hex_to_rgb(""), None);
    }

    #[test]
    fn test_place_empty_span() {
        let s = Span { row: 0, from: 5, to: 5, tone: Tone::Hit };
        assert_eq!(place(&s, 8.0, 16.0, 0.0, 100.0), None);
        let s2 = Span { row: 0, from: 6, to: 5, tone: Tone::Hit };
        assert_eq!(place(&s2, 8.0, 16.0, 0.0, 100.0), None);
    }

    #[test]
    fn test_place_above() {
        let s = Span { row: 0, from: 0, to: 3, tone: Tone::Hit };
        assert_eq!(place(&s, 8.0, 16.0, 2.0, 100.0), None);
    }

    #[test]
    fn test_place_below() {
        let s = Span { row: 10, from: 0, to: 3, tone: Tone::Hit };
        assert_eq!(place(&s, 8.0, 16.0, 0.0, 100.0), None);
    }

    #[test]
    fn test_place_half_visible() {
        let s = Span { row: 10, from: 2, to: 5, tone: Tone::Select };
        let got = place(&s, 8.0, 16.0, 10.5, 100.0);
        let (x, y, w, h) = got.unwrap();
        assert!((x - 16.0).abs() < 1e-9);
        assert!((y + 8.0).abs() < 1e-9);
        assert!((w - 24.0).abs() < 1e-9);
        assert!((h - 16.0).abs() < 1e-9);
    }

    #[test]
    fn test_place_visible() {
        let s = Span { row: 2, from: 1, to: 4, tone: Tone::Current };
        let got = place(&s, 8.0, 16.0, 0.0, 100.0);
        let (x, y, w, h) = got.unwrap();
        assert!((x - 8.0).abs() < 1e-9);
        assert!((y - 32.0).abs() < 1e-9);
        assert!((w - 24.0).abs() < 1e-9);
        assert!((h - 16.0).abs() < 1e-9);
    }

    #[test]
    fn test_current_fill_and_frame() {
        assert!(CURRENT_FILL_ALPHA <= 0.24);
        let (x, y, w, h) = (10.0, 20.0, 40.0, 16.0);
        let t = CURRENT_FRAME_WIDTH;
        for (fx, fy, fw, fh) in frame_rects(x, y, w, h, t) {
            assert!(fx >= x - 1e-9 && fy >= y - 1e-9);
            assert!(fx + fw <= x + w + 1e-9 && fy + fh <= y + h + 1e-9);
        }
    }
}
