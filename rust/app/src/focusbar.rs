//! FocusBar: calm focus-mode display (pill for sprint, card for break).
//! Text is gtk4::Label with CSS classes; shapes are cairo DrawingAreas.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    self, cairo, Align, CssProvider, DrawingArea, Justification, Label, Orientation, Overflow,
    Revealer, RevealerTransitionType, Stack, StackTransitionType,
};

use crate::a11y;
use crate::focus::Snapshot;
use crate::themes::{self, Theme};

const PILL_W: i32 = 420;
const PILL_H: i32 = 30;
const CARD_W: i32 = 520;
const CARD_H: i32 = 230;
const MAX_PILL_CHARS: usize = 34;

struct Shared {
    theme: Cell<&'static Theme>,
    shape: RefCell<&'static str>,
    snap: RefCell<Option<Snapshot>>,
    frac: Cell<f64>,
    paused: Cell<bool>,
    flash_text: RefCell<String>,
    flash_until: Cell<Option<Instant>>,
    flash_source: Cell<Option<glib::SourceId>>,
    celebrate_source: Cell<Option<glib::SourceId>>,
    last_pill_text: RefCell<String>,
    last_pill_time: RefCell<String>,
    last_card_caption: RefCell<String>,
    last_card_msg: RefCell<String>,
    last_card_time: RefCell<String>,
    last_card_count: RefCell<String>,
    last_state: RefCell<String>,
    last_announced: RefCell<(String, &'static str)>,
}

pub struct FocusBar {
    root: gtk4::Box,
    revealer: Revealer,
    stack: Stack,
    pill_overlay: gtk4::Overlay,
    pill_dot: DrawingArea,
    pill_text: Label,
    pill_time: Label,
    pill_prog: DrawingArea,
    card: gtk4::Box,
    card_caption: Label,
    card_msg: Label,
    card_time: Label,
    card_prog: DrawingArea,
    card_hint: Label,
    card_count: Label,
    // Keeps the CSS provider alive for the display.
    #[allow(dead_code)]
    provider: CssProvider,
    sh: Rc<Shared>,
}

impl FocusBar {
    pub fn new(theme: &'static Theme) -> Rc<FocusBar> {
        let sh = Rc::new(Shared {
            theme: Cell::new(theme),
            shape: RefCell::new("hidden"),
            snap: RefCell::new(None),
            frac: Cell::new(0.0),
            paused: Cell::new(false),
            flash_text: RefCell::new(String::new()),
            flash_until: Cell::new(None),
            flash_source: Cell::new(None),
            celebrate_source: Cell::new(None),
            last_pill_text: RefCell::new(String::new()),
            last_pill_time: RefCell::new(String::new()),
            last_card_caption: RefCell::new(String::new()),
            last_card_msg: RefCell::new(String::new()),
            last_card_time: RefCell::new(String::new()),
            last_card_count: RefCell::new(String::new()),
            last_state: RefCell::new(String::new()),
            last_announced: RefCell::new((String::new(), "hidden")),
        });

        // -- pill ------------------------------------------------------
        let pill_dot = DrawingArea::new();
        pill_dot.set_content_width(8);
        pill_dot.set_content_height(8);
        a11y::silent(&pill_dot);
        pill_dot.set_halign(Align::Center);
        pill_dot.set_valign(Align::Center);
        {
            let s = sh.clone();
            pill_dot.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                let paused = s.paused.get();
                let hex = if paused {
                    s.theme.get().fg
                } else {
                    s.theme.get().accent
                };
                let c = themes::hex_rgb(hex);
                let alpha = if paused { 0.45 } else { 0.9 };
                cr.set_source_rgba(c[0] as f64, c[1] as f64, c[2] as f64, alpha);
                let cx = w as f64 / 2.0;
                let cy = h as f64 / 2.0;
                let rad = (w.min(h) as f64) / 2.0 - 0.5;
                let _ = cr.arc(cx, cy, rad.max(0.5), 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            });
});
        }

        let pill_text = Label::new(None);
        pill_text.add_css_class("vfb-text");
        pill_text.set_halign(Align::Start);
        pill_text.set_valign(Align::Center);
        pill_text.set_hexpand(true);
        pill_text.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        pill_text.set_max_width_chars(MAX_PILL_CHARS as i32);
        pill_text.set_single_line_mode(true);

        let pill_time = Label::new(None);
        pill_time.add_css_class("vfb-time");
        pill_time.set_halign(Align::End);
        pill_time.set_valign(Align::Center);

        let pill_box = gtk4::Box::new(Orientation::Horizontal, 8);
        pill_box.set_margin_start(14);
        pill_box.set_margin_end(14);
        pill_box.set_valign(Align::Center);
        pill_box.set_halign(Align::Fill);
        pill_box.append(&pill_dot);
        pill_box.append(&pill_text);
        pill_box.append(&pill_time);

        let pill_prog = DrawingArea::new();
        pill_prog.set_content_height(2);
        a11y::silent(&pill_prog);
        pill_prog.set_hexpand(true);
        pill_prog.set_halign(Align::Fill);
        pill_prog.set_valign(Align::End);
        pill_prog.set_margin_start(14);
        pill_prog.set_margin_end(14);
        pill_prog.set_margin_bottom(3);
        {
            let s = sh.clone();
            pill_prog.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                let wf = w as f64;
                let y = h as f64 / 2.0;
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_width(2.0);
                let [r, g, b] = crate::omarchy::white();
                cr.set_source_rgba(r, g, b, 0.08);
                cr.move_to(1.0, y);
                cr.line_to(wf - 1.0, y);
                let _ = cr.stroke();
                let frac = s.frac.get().clamp(0.0, 1.0);
                if frac > 0.001 {
                    let a = themes::hex_rgb(s.theme.get().accent);
                    cr.set_source_rgba(a[0] as f64, a[1] as f64, a[2] as f64, 0.75);
                    cr.move_to(1.0, y);
                    cr.line_to(1.0 + (wf - 2.0) * frac, y);
                    let _ = cr.stroke();
                }
            });
});
        }

        let pill_overlay = gtk4::Overlay::new();
        pill_overlay.add_css_class("vfb-pill");
        pill_overlay.set_size_request(PILL_W, PILL_H);
        pill_overlay.set_halign(Align::Center);
        pill_overlay.set_valign(Align::Center);
        pill_overlay.set_overflow(Overflow::Hidden);
        pill_overlay.set_child(Some(&pill_box));
        pill_overlay.add_overlay(&pill_prog);

        // -- card ------------------------------------------------------
        let card_caption = Label::new(None);
        card_caption.add_css_class("vfb-caption");
        card_caption.set_halign(Align::Center);
        card_caption.set_margin_top(22);

        let card_msg = Label::new(None);
        card_msg.add_css_class("vfb-msg");
        card_msg.set_halign(Align::Center);
        card_msg.set_margin_top(14);
        card_msg.set_wrap(true);
        card_msg.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        card_msg.set_justify(Justification::Center);
        card_msg.set_max_width_chars(40);
        card_msg.set_lines(2);
        card_msg.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        let card_time = Label::new(None);
        card_time.add_css_class("vfb-count");
        card_time.set_halign(Align::Center);
        card_time.set_margin_top(10);

        let card_prog = DrawingArea::new();
        card_prog.set_content_height(3);
        a11y::silent(&card_prog);
        card_prog.set_hexpand(true);
        card_prog.set_halign(Align::Fill);
        card_prog.set_valign(Align::Center);
        card_prog.set_margin_start(40);
        card_prog.set_margin_end(40);
        card_prog.set_margin_top(16);
        {
            let s = sh.clone();
            card_prog.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                let wf = w as f64;
                let y = h as f64 / 2.0;
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_width(3.0);
                let [r, g, b] = crate::omarchy::white();
                cr.set_source_rgba(r, g, b, 0.10);
                cr.move_to(1.5, y);
                cr.line_to(wf - 1.5, y);
                let _ = cr.stroke();
                let frac = s.frac.get().clamp(0.0, 1.0);
                if frac > 0.001 {
                    let a = themes::hex_rgb(s.theme.get().accent);
                    cr.set_source_rgba(a[0] as f64, a[1] as f64, a[2] as f64, 0.65);
                    cr.move_to(1.5, y);
                    cr.line_to(1.5 + (wf - 3.0) * frac, y);
                    let _ = cr.stroke();
                }
            });
});
        }

        let card_hint = Label::new(None);
        card_hint.add_css_class("vfb-hint");
        card_hint.set_halign(Align::Center);
        card_hint.set_margin_top(16);

        let card_count = Label::new(None);
        card_count.add_css_class("vfb-count-small");
        card_count.set_halign(Align::Center);
        card_count.set_margin_top(6);
        card_count.set_visible(false);

        let card = gtk4::Box::new(Orientation::Vertical, 0);
        card.add_css_class("vfb-card");
        card.set_size_request(CARD_W, CARD_H);
        card.set_halign(Align::Center);
        card.set_valign(Align::Center);
        card.append(&card_caption);
        card.append(&card_msg);
        card.append(&card_time);
        card.append(&card_prog);
        card.append(&card_hint);
        card.append(&card_count);

        // -- stack / revealer / root -----------------------------------
        let stack = Stack::new();
        stack.set_transition_type(StackTransitionType::Crossfade);
        stack.set_transition_duration(250);
        stack.set_vhomogeneous(false);
        stack.set_hhomogeneous(false);
        stack.add_named(&pill_overlay, Some("pill"));
        stack.add_named(&card, Some("card"));
        stack.set_visible_child_name("pill");

        let revealer = Revealer::new();
        revealer.set_transition_type(RevealerTransitionType::Crossfade);
        revealer.set_transition_duration(250);
        revealer.set_reveal_child(false);
        revealer.set_child(Some(&stack));

        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.set_halign(Align::Center);
        root.set_valign(Align::Start);
        root.set_margin_top(10);
        root.set_can_target(false);
        a11y::part(&root, gtk4::AccessibleRole::Status, "Focus mode");
        root.append(&revealer);

        // -- css -------------------------------------------------------
        let provider = CssProvider::new();
        let css = build_css(theme);
        crate::omarchy::style(&provider, &css);
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }

        Rc::new(FocusBar {
            root,
            revealer,
            stack,
            pill_overlay,
            pill_dot,
            pill_text,
            pill_time,
            pill_prog,
            card,
            card_caption,
            card_msg,
            card_time,
            card_prog,
            card_hint,
            card_count,
            provider,
            sh,
        })
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    /// Called about once a second, and at once after every engine event.
    pub fn update(&self, snap: &Snapshot) {
        *self.sh.snap.borrow_mut() = Some(snap.clone());
        let state = snap.state.as_str();
        let shape = if state.is_empty() || state == "off" || state == "idle" {
            "hidden"
        } else if state == "break" {
            "card"
        } else {
            "pill"
        };
        let announce = {
            let mut last = self.sh.last_announced.borrow_mut();
            let old_shape = last.1;
            let changed = last.0 != state || old_shape != shape;
            if changed {
                *last = (state.to_string(), shape);
            }
            changed && !(old_shape == "hidden" && shape == "hidden")
        };
        if announce {
            let words = announce_words(state, shape, snap.remaining_s as i64);
            a11y::say(&self.root, &words, false);
        }
        if shape == "hidden" {
            self.set_shape("hidden");
            self.revealer.set_reveal_child(false);
            self.sh.last_state.borrow_mut().clear();
            return;
        }
        self.set_shape(shape);
        self.revealer.set_reveal_child(true);

        let state_changed = *self.sh.last_state.borrow() != state;
        if state_changed {
            *self.sh.last_state.borrow_mut() = state.to_string();
            if let Some(id) = self.sh.flash_source.take() {
                id.stop();
            }
            self.sh.flash_text.borrow_mut().clear();
            self.sh.flash_until.set(None);
            refresh_pill_text(&self.sh, &self.pill_text);
        }

        let paused = state == "paused";
        self.sh.paused.set(paused);

        let frac = snap.progress.clamp(0.0, 1.0);
        let frac_changed = (frac - self.sh.frac.get()).abs() > 0.004;
        self.sh.frac.set(frac);
        if frac_changed {
            self.pill_prog.queue_draw();
            self.card_prog.queue_draw();
        }
        self.pill_dot.queue_draw();

        // pill
        let text = pill_text_for(&self.sh);
        set_label(&self.pill_text, &self.sh.last_pill_text, &text);
        let time = if paused {
            "paused".to_string()
        } else {
            fmt_clock(snap.remaining_s as f64)
        };
        set_label(&self.pill_time, &self.sh.last_pill_time, &time);

        // card
        let caption = if snap.long_break {
            "L O N G   B R E A K"
        } else {
            "B R E A K"
        };
        set_label(&self.card_caption, &self.sh.last_card_caption, caption);
        let msg = if snap.message.is_empty() {
            "Take a breath.".to_string()
        } else {
            snap.message.clone()
        };
        set_label(&self.card_msg, &self.sh.last_card_msg, &msg);
        let ctime = fmt_clock(snap.remaining_s as f64);
        set_label(&self.card_time, &self.sh.last_card_time, &ctime);
        let count = if snap.sprints_today > 0 {
            format!("sprint {} today", snap.sprints_today)
        } else {
            String::new()
        };
        set_label(&self.card_count, &self.sh.last_card_count, &count);
        self.card_count.set_visible(!count.is_empty());

        // The hint of the break card takes its keys from the table.
        let mac = crate::os::is_mac();
        let k1 = crate::keymap::pretty(&crate::keymap::first_key("focus-break", mac), mac);
        let k2 = crate::keymap::pretty(&crate::keymap::first_key("focus-start-15", mac), mac);
        let hint = match (k1.is_empty(), k2.is_empty()) {
            (false, false) => format!("{}  back to work      {}  more options", k1, k2),
            (false, true) => format!("{}  back to work", k1),
            (true, false) => format!("{}  more options", k2),
            (true, true) => String::new(),
        };
        if self.card_hint.text() != hint {
            self.card_hint.set_text(&hint);
        }
    }

    pub fn celebrate(&self) {
        if let Some(id) = self.sh.celebrate_source.take() {
            id.stop();
        }
        if crate::calm::still() {
            return;
        }
        self.pill_overlay.add_css_class("vfb-celebrate");
        let sh = self.sh.clone();
        let pill = self.pill_overlay.clone();
        let id = crate::timers::timeout_add_local_once(Duration::from_millis(900), move || {
            sh.celebrate_source.set(None);
            pill.remove_css_class("vfb-celebrate");
        });
        self.sh.celebrate_source.set(Some(id));
    }

    pub fn flash_text(&self, text: &str, seconds: f64) {
        if let Some(id) = self.sh.flash_source.take() {
            id.stop();
        }
        if text.is_empty() {
            self.sh.flash_text.borrow_mut().clear();
            self.sh.flash_until.set(None);
            refresh_pill_text(&self.sh, &self.pill_text);
            return;
        }
        *self.sh.flash_text.borrow_mut() = text.to_string();
        let secs = if seconds.is_finite() && seconds > 0.05 {
            seconds
        } else {
            0.05
        };
        self.sh
            .flash_until
            .set(Some(Instant::now() + Duration::from_secs_f64(secs)));
        refresh_pill_text(&self.sh, &self.pill_text);
        let sh = self.sh.clone();
        let label = self.pill_text.clone();
        let id = crate::timers::timeout_add_local_once(Duration::from_secs_f64(secs), move || {
            sh.flash_source.set(None);
            sh.flash_text.borrow_mut().clear();
            sh.flash_until.set(None);
            refresh_pill_text(&sh, &label);
        });
        self.sh.flash_source.set(Some(id));
    }

    pub fn shape(&self) -> &'static str {
        *self.sh.shape.borrow()
    }

    /// Extra top margin the pane area needs so the first terminal row
    /// starts below the focus pill or card. 0 when nothing is shown.
    pub fn top_inset(&self) -> i32 {
        let shape = self.shape();
        let allocated = match shape {
            "pill" => self.pill_overlay.height(),
            "card" => self.card.height(),
            _ => 0,
        };
        inset_for(shape, allocated)
    }

    /// One line for tests: `FOCUSBAR shape=pill time=14:59 text="write the spec" paused=false`
    pub fn dump(&self) -> String {
        let shape = self.shape();
        let paused = self.sh.paused.get();
        let time = if paused {
            "paused".to_string()
        } else {
            let snap = self.sh.snap.borrow();
            match snap.as_ref() {
                Some(s) => fmt_clock(s.remaining_s as f64),
                None => "0:00".to_string(),
            }
        };
        let text = pill_text_for(&self.sh);
        format!(
            "FOCUSBAR shape={} time={} text=\"{}\" paused={}",
            shape, time, text, paused
        )
    }

    fn set_shape(&self, shape: &'static str) {
        if *self.sh.shape.borrow() == shape {
            return;
        }
        *self.sh.shape.borrow_mut() = shape;
        match shape {
            "pill" => self.stack.set_visible_child_name("pill"),
            "card" => self.stack.set_visible_child_name("card"),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------- helpers

/// Extra top margin for the pane area. Uses the requested size until GTK has
/// allocated the widget, so the first frame is not covered.
fn announce_words(state: &str, shape: &str, remaining_s: i64) -> String {
    if state.is_empty() || state == "off" || state == "idle" {
        return "Focus mode is off".to_string();
    }
    if shape == "card" {
        return "Break".to_string();
    }
    let mins = (remaining_s.max(0) + 59) / 60;
    format!("Sprint, {} minutes", mins)
}

fn inset_for(shape: &str, allocated: i32) -> i32 {
    let fallback = match shape {
        "pill" => PILL_H,
        "card" => CARD_H,
        _ => return 0,
    };
    let h = if allocated > 0 { allocated } else { fallback };
    h + 8
}

fn pill_text_for(sh: &Shared) -> String {
    let now = Instant::now();
    let flash = sh.flash_text.borrow().clone();
    if !flash.is_empty() {
        if let Some(t) = sh.flash_until.get() {
            if now < t {
                return cut_text(&flash, MAX_PILL_CHARS);
            }
        }
    }
    let raw = {
        let snap = sh.snap.borrow();
        match snap.as_ref() {
            Some(s) => {
                if s.state == "break" {
                    "Focus".to_string()
                } else if !s.step.is_empty() {
                    s.step.clone()
                } else if !s.goal.is_empty() {
                    s.goal.clone()
                } else {
                    "Focus".to_string()
                }
            }
            None => "Focus".to_string(),
        }
    };
    cut_text(&raw, MAX_PILL_CHARS)
}

fn refresh_pill_text(sh: &Shared, label: &Label) {
    let text = pill_text_for(sh);
    if *sh.last_pill_text.borrow() != text {
        *sh.last_pill_text.borrow_mut() = text.clone();
        label.set_text(&text);
    }
}

fn set_label(label: &Label, cache: &RefCell<String>, text: &str) {
    if *cache.borrow() != text {
        *cache.borrow_mut() = text.to_string();
        label.set_text(text);
    }
}

fn rgba_from_rgb(rgb: [f32; 3], alpha: f32) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as i32;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as i32;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as i32;
    format!("rgba({}, {}, {}, {:.3})", r, g, b, alpha.clamp(0.0, 1.0))
}

pub fn hex_rgba(hex: &str, alpha: f32) -> String {
    let c = themes::hex_rgb(hex);
    rgba_from_rgb(c, alpha)
}

fn build_css(theme: &Theme) -> String {
    let bg = rgba_from_rgb(theme.bg, 0.78);
    let fg = theme.fg;
    let accent = theme.accent;
    format!(
        ".vfb-pill {{ background-color: {bg}; border: 1px solid {fg10}; border-radius: 15px; }}\n\
         .vfb-pill.vfb-celebrate {{ border-color: {acc90}; box-shadow: 0 0 12px {acc35}; }}\n\
         .vfb-card {{ background-color: {bg}; border: 1px solid {fg12}; border-radius: 22px; box-shadow: 0 0 28px {acc22}; }}\n\
         .vfb-text {{ color: {fg88}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 12pt; }}\n\
         .vfb-time {{ color: {fg92}; font-family: \"Ubuntu Mono\", monospace; font-size: 12pt; }}\n\
         .vfb-caption {{ color: {fg55}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 10pt; }}\n\
         .vfb-msg {{ color: {fg94}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 16pt; }}\n\
         .vfb-count {{ color: {fg92}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 30pt; font-weight: 300; }}\n\
         .vfb-hint {{ color: {fg45}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 10pt; }}\n\
         .vfb-count-small {{ color: {fg50}; font-family: \"Ubuntu Sans\", Ubuntu, sans-serif; font-size: 9pt; }}\n",
        bg = bg,
        fg10 = hex_rgba(fg, 0.10),
        fg12 = hex_rgba(fg, 0.12),
        fg45 = hex_rgba(fg, 0.45),
        fg50 = hex_rgba(fg, 0.50),
        fg55 = hex_rgba(fg, 0.55),
        fg88 = hex_rgba(fg, 0.88),
        fg92 = hex_rgba(fg, 0.92),
        fg94 = hex_rgba(fg, 0.94),
        acc22 = hex_rgba(accent, 0.22),
        acc35 = hex_rgba(accent, 0.35),
        acc90 = hex_rgba(accent, 0.90),
    )
}

/// "14:59", "1:02:03"; negative or non-finite -> "0:00".
pub fn fmt_clock(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".to_string();
    }
    let total = seconds.round() as i64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// Shorten to `max_chars` characters, ending with an ellipsis when cut.
pub fn cut_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('\u{2026}');
    out
}

// ---------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats() {
        assert_eq!(fmt_clock(899.0), "14:59");
        assert_eq!(fmt_clock(0.0), "0:00");
        assert_eq!(fmt_clock(-5.0), "0:00");
        assert_eq!(fmt_clock(59.4), "0:59");
        assert_eq!(fmt_clock(60.0), "1:00");
        assert_eq!(fmt_clock(3723.0), "1:02:03");
        assert_eq!(fmt_clock(f64::NAN), "0:00");
    }

    #[test]
    fn text_cut() {
        assert_eq!(cut_text("hello", 10), "hello");
        assert_eq!(cut_text("hello", 5), "hello");
        assert_eq!(cut_text("hello world", 8), "hello w\u{2026}");
        assert_eq!(cut_text("abc", 0), "");
        assert_eq!(cut_text("", 4), "");
    }

    #[test]
    fn rgba_strings() {
        assert_eq!(hex_rgba("#ff8000", 0.5), "rgba(255, 128, 0, 0.500)");
        assert_eq!(hex_rgba("#000000", 1.0), "rgba(0, 0, 0, 1.000)");
        assert_eq!(hex_rgba("#ffffff", 0.0), "rgba(255, 255, 255, 0.000)");
    }

    #[test]
    fn inset_rules() {
        assert_eq!(inset_for("hidden", 0), 0);
        assert_eq!(inset_for("hidden", 50), 0);
        assert_eq!(inset_for("pill", 0), PILL_H + 8);
        assert_eq!(inset_for("pill", PILL_H), PILL_H + 8);
        assert_eq!(inset_for("pill", 40), 48);
        assert_eq!(inset_for("card", 0), CARD_H + 8);
        assert_eq!(inset_for("card", CARD_H), CARD_H + 8);
        assert_eq!(inset_for("card", 100), 108);
    }
}
