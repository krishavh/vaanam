//! Top bar for the Rust window: sky label and round action buttons.
//! Ports the right side of vaanam/topbar.py; tabs and window buttons stay in main.rs.

use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{self, cairo, Align, CssProvider, DrawingArea, EventControllerMotion, GestureClick, Label, Orientation};

use crate::themes::Theme;

const BTN_R: f64 = 15.0;
const KOLAM_W: i32 = 84; // sign and word: the way into Kolam mode

struct Button {
    id: &'static str,
    area: DrawingArea,
}

pub struct TopBar {
    root: gtk4::Box,
    left: gtk4::Box,
    label: Label,
    pill: Label,
    buttons: Vec<Button>,
    accent: Rc<Cell<[f64; 3]>>,
    kolam_on: Rc<Cell<bool>>,
    action: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
    provider: CssProvider,
}

impl TopBar {
    pub fn new(theme: &'static Theme) -> Rc<TopBar> {
        let accent = Rc::new(Cell::new(hex_rgb(theme.accent)));
        let kolam_on = Rc::new(Cell::new(crate::is_kolam(theme.name)));
        let action: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>> = Rc::new(RefCell::new(None));

        let provider = CssProvider::new();
        crate::omarchy::style(&provider, &build_css(theme));
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }

        let root = gtk4::Box::new(Orientation::Horizontal, 0);
        root.add_css_class("vaanam-topbar");
        root.set_hexpand(true);
        root.set_vexpand(false);

        let left = gtk4::Box::new(Orientation::Horizontal, 0);
        left.set_valign(Align::Center);

        let spacer = gtk4::Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);

        let label = Label::new(Some(&spaced_label(theme.name)));
        label.add_css_class("topbar-sky");
        label.set_valign(Align::Center);

        let buttons_box = gtk4::Box::new(Orientation::Horizontal, 0);
        buttons_box.set_valign(Align::Center);

        let mut buttons = Vec::new();
        for id in button_ids(true) {
            let area = DrawingArea::new();
            area.set_content_width(if id == "kolam" { KOLAM_W } else { 30 });
            area.set_content_height(30);
            area.add_css_class("topbar-btn");
            area.set_valign(Align::Center);
            area.set_cursor_from_name(Some("pointer"));
            area.set_focusable(false);
            area.set_focus_on_click(false);
            area.set_tooltip_text(Some(&tooltip_for(id, crate::os::is_mac())));

            let hovered = Rc::new(Cell::new(false));
            let hovered_draw = hovered.clone();
            let accent_draw = accent.clone();
            let kolam_draw = kolam_on.clone();
            area.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if id == "kolam" {
                    draw_kolam(cr, w, h, hovered_draw.get(), kolam_draw.get(), accent_draw.get());
                } else {
                    draw_button(cr, w, h, id, &hovered_draw, &accent_draw);
                }
            });
});

            let motion = EventControllerMotion::new();
            let hovered_enter = hovered.clone();
            let area_enter = area.clone();
            motion.connect_enter(move |_c, _x, _y| {
 crate::crash::guard("enter", || {
                hovered_enter.set(true);
                area_enter.queue_draw();
            });
});
            let hovered_leave = hovered.clone();
            let area_leave = area.clone();
            motion.connect_leave(move |_c| {
 crate::crash::guard("leave", || {
                hovered_leave.set(false);
                area_leave.queue_draw();
            });
});
            area.add_controller(motion);

            let click = GestureClick::new();
            click.set_button(1);
            let action_click = action.clone();
            click.connect_released(move |_g, _n, _x, _y| {
 crate::crash::guard("released", || {
                fire_action(&action_click, id);
            });
});
            area.add_controller(click);

            buttons_box.append(&area);
            buttons.push(Button { id, area });
        }

        // The words of the update button. They show only when there is something to do.
        let pill = Label::new(None);
        pill.add_css_class("topbar-update");
        pill.set_valign(Align::Center);
        pill.set_visible(false);
        pill.set_cursor_from_name(Some("pointer"));
        let press = GestureClick::new();
        press.set_button(1);
        let action_pill = action.clone();
        press.connect_released(move |_g, _n, _x, _y| {
            crate::crash::guard("update", || fire_action(&action_pill, "update"));
        });
        pill.add_controller(press);

        root.append(&left);
        root.append(&spacer);
        root.append(&pill);
        root.append(&label);
        root.append(&buttons_box);

        let bar = Rc::new(TopBar {
            root,
            left,
            label,
            pill,
            buttons,
            accent,
            kolam_on,
            action,
            provider,
        });
        bar.set_voice_visible(false);
        bar
    }

    pub fn widget(&self) -> gtk4::Box {
        self.root.clone()
    }

    pub fn set_left(&self, w: &impl IsA<gtk4::Widget>) {
        self.left.append(w);
    }

    pub fn connect_action<F: Fn(&str) + 'static>(&self, f: F) {
        let cb: Rc<dyn Fn(&str)> = Rc::new(f);
        *self.action.borrow_mut() = Some(cb);
    }

    pub fn set_theme(&self, theme: &'static Theme) {
        self.kolam_on.set(crate::is_kolam(theme.name));
        self.accent.set(hex_rgb(theme.accent));
        self.label.set_text(&spaced_label(theme.name));
        crate::omarchy::style(&self.provider, &build_css(theme));
        for b in &self.buttons {
            b.area.queue_draw();
        }
    }

    /// The update button: words = there is something to do, None = only the small arrow.
    pub fn set_update(&self, words: Option<&str>, tip: &str, busy: bool) {
        self.pill.set_text(words.unwrap_or(""));
        self.pill.set_visible(words.is_some());
        self.pill.set_tooltip_text(Some(tip));
        if busy {
            self.pill.add_css_class("topbar-update-busy");
        } else {
            self.pill.remove_css_class("topbar-update-busy");
        }
        for b in self.buttons.iter().filter(|b| b.id == "update") {
            b.area.set_visible(words.is_none());
            b.area.set_tooltip_text(Some(tip));
        }
    }

    pub fn set_voice_visible(&self, on: bool) {
        for b in &self.buttons {
            if b.id == "voice" {
                b.area.set_visible(on);
            }
        }
    }

    pub fn state_line(&self) -> String {
        let shown = gtk4::prelude::WidgetExt::is_visible(&self.root);
        let sky = self.label.text().to_string();
        let mut ids = Vec::new();
        for b in &self.buttons {
            if gtk4::prelude::WidgetExt::is_visible(&b.area) {
                ids.push(b.id);
            }
        }
        format!(
            "TOPBAR shown={} sky=\"{}\" buttons={}",
            shown,
            sky,
            ids.join(",")
        )
    }
}

fn fire_action(action: &Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>, id: &str) {
    let cb = action.borrow().clone();
    if let Some(f) = cb {
        f(id);
    }
}

/// The kolam button: a small loop kolam around four dots, and the word. Filled while the mode is on.
fn draw_kolam(cr: &cairo::Context, w: i32, h: i32, hover: bool, on: bool, accent: [f64; 3]) {
    let (w, h) = (w as f64, h as f64);
    let (r, x0, y0, x1, y1) = (13.0, 1.0, h / 2.0 - 13.0, w - 1.0, h / 2.0 + 13.0);
    cr.new_sub_path();
    cr.arc(x1 - r, y0 + r, r, -PI / 2.0, PI / 2.0);
    cr.arc(x0 + r, y0 + r, r, PI / 2.0, 3.0 * PI / 2.0);
    cr.close_path();
    let _ = y1;
    let (fill, ink) = match (on, hover) {
        (true, _) => (0.24, 1.0),
        (false, true) => (0.13, 0.95),
        (false, false) => (0.05, 0.72),
    };
    let c = if on || hover { accent } else { [1.0, 1.0, 1.0] };
    cr.set_source_rgba(c[0], c[1], c[2], fill);
    let _ = cr.fill();
    // one line: crossing in the middle, a loop around each of the four dots
    let (cx, cy, s) = (18.0, h / 2.0, 3.6);
    cr.set_source_rgba(c[0], c[1], c[2], ink);
    cr.set_line_width(1.25);
    for i in 0..4 {
        let a = i as f64 * PI / 2.0 + PI / 4.0;
        let (dx, dy) = (a.cos() * s * 1.45, a.sin() * s * 1.45);
        cr.new_sub_path();
        cr.move_to(cx, cy);
        cr.arc(cx + dx, cy + dy, s * 0.86, a - PI * 0.72, a + PI * 0.72);
        cr.close_path();
        let _ = cr.stroke();
        cr.arc(cx + dx, cy + dy, 0.95, 0.0, TAU);
        let _ = cr.fill();
    }
    cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(12.0);
    if w >= 70.0 {
        cr.move_to(33.0, cy + 4.2);
        let _ = cr.show_text("Kolam");
    }
}

fn draw_button(
    cr: &cairo::Context,
    w: i32,
    h: i32,
    id: &str,
    hovered: &Rc<Cell<bool>>,
    accent: &Rc<Cell<[f64; 3]>>,
) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    let is_hover = hovered.get();

    if is_hover {
        let [r, g, b] = crate::omarchy::white();
        cr.set_source_rgba(r, g, b, 0.10);
        let _ = cr.arc(cx, cy, BTN_R, 0.0, TAU);
        let _ = cr.fill();
    }

    let (col, alpha) = if is_hover {
        (accent.get(), 0.95)
    } else {
        (crate::omarchy::white(), 0.62)
    };
    cr.set_source_rgba(col[0], col[1], col[2], alpha);
    cr.set_line_width(1.6);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    match id {
        "ssh" => {
            cr.set_line_width(1.5);
            let _ = cr.move_to(cx - 7.0, cy - 2.5);
            let _ = cr.line_to(cx + 7.0, cy - 2.5);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + 7.0, cy - 2.5);
            let _ = cr.line_to(cx + 3.5, cy - 5.0);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + 7.0, cy - 2.5);
            let _ = cr.line_to(cx + 3.5, cy + 0.0);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + 7.0, cy + 2.5);
            let _ = cr.line_to(cx - 7.0, cy + 2.5);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 7.0, cy + 2.5);
            let _ = cr.line_to(cx - 3.5, cy + 0.0);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 7.0, cy + 2.5);
            let _ = cr.line_to(cx - 3.5, cy + 5.0);
            let _ = cr.stroke();
        }
        "voice" => {
            cr.set_line_width(1.5);
            let _ = cr.new_sub_path();
            let _ = cr.arc(cx, cy - 4.0, 2.5, PI, 0.0);
            let _ = cr.line_to(cx + 2.5, cy + 1.5);
            let _ = cr.arc(cx, cy + 1.5, 2.5, 0.0, PI);
            let _ = cr.close_path();
            let _ = cr.stroke();
            let _ = cr.new_sub_path();
            let _ = cr.arc(cx, cy + 1.5, 5.5, 0.0, PI);
            let _ = cr.stroke();
            let _ = cr.move_to(cx, cy + 7.0);
            let _ = cr.line_to(cx, cy + 10.0);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 3.0, cy + 10.0);
            let _ = cr.line_to(cx + 3.0, cy + 10.0);
            let _ = cr.stroke();
        }
        "palette" => {
            let _ = cr.arc(cx - 1.5, cy - 1.5, 5.0, 0.0, TAU);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + 2.2, cy + 2.2);
            let _ = cr.line_to(cx + 6.0, cy + 6.0);
            let _ = cr.stroke();
            let _ = cr.arc(cx - 1.5, cy - 1.5, 1.4, 0.0, TAU);
            let _ = cr.fill();
        }
        "starmap" => {
            let _ = cr.move_to(cx, cy - 7.0);
            let _ = cr.line_to(cx + 2.0, cy - 2.0);
            let _ = cr.line_to(cx + 7.0, cy);
            let _ = cr.line_to(cx + 2.0, cy + 2.0);
            let _ = cr.line_to(cx, cy + 7.0);
            let _ = cr.line_to(cx - 2.0, cy + 2.0);
            let _ = cr.line_to(cx - 7.0, cy);
            let _ = cr.line_to(cx - 2.0, cy - 2.0);
            let _ = cr.close_path();
            let _ = cr.stroke();
        }
        "next-sky" => {
            let _ = cr.arc(cx, cy, 6.5, 0.0, TAU);
            let _ = cr.stroke();
            let _ = cr.arc(cx, cy, 6.5, PI / 2.0, 3.0 * PI / 2.0);
            let _ = cr.close_path();
            let _ = cr.fill();
        }
        "update" => {
            // an arrow down onto a line
            cr.set_line_width(1.6);
            let _ = cr.move_to(cx, cy - 6.5);
            let _ = cr.line_to(cx, cy + 2.5);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 4.0, cy - 1.2);
            let _ = cr.line_to(cx, cy + 2.8);
            let _ = cr.line_to(cx + 4.0, cy - 1.2);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 6.0, cy + 6.5);
            let _ = cr.line_to(cx + 6.0, cy + 6.5);
            let _ = cr.stroke();
        }
        "toggle-hud" => {
            let _ = cr.rectangle(cx - 6.5, cy - 5.5, 13.0, 11.0);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + 1.5, cy - 5.5);
            let _ = cr.line_to(cx + 1.5, cy + 5.5);
            let _ = cr.stroke();
            let _ = cr.move_to(cx - 4.5, cy + 2.0);
            let _ = cr.line_to(cx - 1.5, cy + 2.0);
            let _ = cr.move_to(cx - 4.5, cy - 1.0);
            let _ = cr.line_to(cx - 1.5, cy - 1.0);
            let _ = cr.stroke();
        }
        _ => {}
    }
}

fn build_css(theme: &Theme) -> String {
    let fg = hex_rgb(theme.fg);
    let r = (fg[0] * 255.0).round() as i32;
    let g = (fg[1] * 255.0).round() as i32;
    let b = (fg[2] * 255.0).round() as i32;
    format!(
        ".vaanam-topbar {{ min-height: 44px; margin-bottom: 6px; }}\n\
         .topbar-sky {{ color: rgba({}, {}, {}, 0.45); font-size: 8.5pt; margin-left: 10px; margin-right: 10px; }}\n\
         .topbar-btn {{ min-width: 30px; min-height: 30px; margin-left: 3px; margin-right: 3px; }}\n\
         .topbar-update {{ background-color: {}; color: #0b0d14; font-size: 9.5pt; font-weight: 700; border-radius: 13px; padding: 4px 13px; }}\n\
         .topbar-update-busy {{ background-color: alpha({}, 0.22); color: {}; }}\n",
        r, g, b, theme.accent, theme.accent, theme.accent
    )
}

pub fn spaced_label(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        for up in ch.to_uppercase() {
            out.push(up);
        }
    }
    out
}

pub fn button_ids(voice: bool) -> Vec<&'static str> {
    if voice {
        vec!["kolam", "ssh", "voice", "palette", "starmap", "next-sky", "toggle-hud", "update"]
    } else {
        vec!["kolam", "ssh", "palette", "starmap", "next-sky", "toggle-hud", "update"]
    }
}

pub fn tooltip_for(id: &str, mac: bool) -> String {
    let label = match id {
        "ssh" => "ssh hosts",
        "voice" => "Voice",
        "palette" => "Everything",
        "kolam" => "Kolam mode",
        "starmap" => "Star map",
        "next-sky" => "Next sky",
        "toggle-hud" => "Side panel",
        "update" => "Update",
        _ => return String::new(),
    };
    let key = crate::keymap::pretty(&crate::keymap::first_key(id, mac), mac);
    if key.is_empty() {
        label.to_string()
    } else {
        format!("{}  {}", label, key)
    }
}

pub fn hex_rgb(hex: &str) -> [f64; 3] {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return [0.36, 1.0, 0.78];
    }
    let v = match u32::from_str_radix(s, 16) {
        Ok(v) => v,
        Err(_) => return [0.36, 1.0, 0.78],
    };
    [
        ((v >> 16) & 0xFF) as f64 / 255.0,
        ((v >> 8) & 0xFF) as f64 / 255.0,
        (v & 0xFF) as f64 / 255.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaced_label_works() {
        assert_eq!(spaced_label("ember"), "E M B E R");
        assert_eq!(spaced_label(""), "");
        assert_eq!(spaced_label("ab"), "A B");
    }

    #[test]
    fn button_ids_match() {
        assert_eq!(
            button_ids(false),
            vec!["kolam", "ssh", "palette", "starmap", "next-sky", "toggle-hud", "update"]
        );
        assert_eq!(
            button_ids(true),
            vec!["kolam", "ssh", "voice", "palette", "starmap", "next-sky", "toggle-hud", "update"]
        );
    }

    #[test]
    fn hex_rgb_parses() {
        let c = hex_rgb("#ffa24a");
        assert!((c[0] - 1.0).abs() < 1e-9);
        assert!((c[1] - 162.0 / 255.0).abs() < 1e-9);
        assert!((c[2] - 74.0 / 255.0).abs() < 1e-9);
        let d = hex_rgb("ffa24a");
        assert!((d[0] - c[0]).abs() < 1e-9);
        assert!((d[1] - c[1]).abs() < 1e-9);
        assert!((d[2] - c[2]).abs() < 1e-9);
        assert_eq!(hex_rgb("zzz"), [0.36, 1.0, 0.78]);
        assert_eq!(hex_rgb("#12"), [0.36, 1.0, 0.78]);
    }

    #[test]
    fn tooltips() {
        assert!(tooltip_for("next-sky", false).starts_with("Next sky"));
        assert_eq!(tooltip_for("nope", false), "");
    }

    // kolam word clipped on narrow widget
    #[test]
    fn kolam_word_skipped_when_narrow() {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 60, 30).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            draw_kolam(&cr, 60, 30, false, false, [1.0, 1.0, 1.0]);
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let mut right_col_ink = 0usize;
        surface
            .with_data(|data| {
                for y in 0..30usize {
                    let off = y * stride + 59 * 4;
                    if data[off] != 0
                        || data[off + 1] != 0
                        || data[off + 2] != 0
                        || data[off + 3] != 0
                    {
                        right_col_ink += 1;
                    }
                }
            })
            .unwrap();
        // The loop stroke touches the right edge at one row only; a clipped word
        // would paint many rows in the last column.
        assert!(
            right_col_ink <= 3,
            "word drawn past the right edge on a narrow widget ({} ink rows)",
            right_col_ink
        );
    }
}
