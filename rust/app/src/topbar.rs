//! Top bar for the Rust window: sky label and round action buttons.
//! Ports the right side of vaanam/topbar.py; tabs and window buttons stay in main.rs.

use std::cell::{Cell, RefCell};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{self, cairo, Align, CssProvider, DrawingArea, EventControllerMotion, EventControllerFocus, GestureClick, Label, Orientation};

use crate::a11y;
use crate::themes::Theme;

const BTN_R: f64 = 15.0;
const KOLAM_W: i32 = 84; // sign and word: the way into Kolam mode

/// How much of the top row is shown. 0 = all.
/// 1 = no name of the sky. 2 = also the kolam button without its word. 3 = also without next-sky and starmap.
/// 4 = also without ssh and voice. 5 = also without the kolam button and the small update arrow.
pub const MOST: u8 = 5;

/// Pure. Is this button shown at this level? palette and toggle-hud always.
pub fn shown_at(id: &str, level: u8) -> bool {
    match id {
        "palette" | "toggle-hud" => true,
        "kolam" => level < 5,
        "next-sky" | "starmap" => level < 3,
        "ssh" | "voice" => level < 4,
        "update" => level < 5,
        _ => true,
    }
}

/// Pure. The smallest level at which `tabs` px are left for the tabs. `width` = width of the row,
/// `needs` = px of the fixed parts for each level 0..=MOST. When no level is enough: MOST.
pub fn level_for(width: i32, tabs: i32, needs: &[i32; 6]) -> u8 {
    for level in 0..=MOST {
        if width - needs[level as usize] >= tabs {
            return level;
        }
    }
    MOST
}

struct Button {
    id: &'static str,
    area: DrawingArea,
}

pub struct TopBar {
    root: gtk4::Box,
    row: gtk4::Box,
    left: gtk4::Box,
    label: Label,
    pill: Label,
    buttons: Vec<Button>,
    accent: Rc<Cell<[f64; 3]>>,
    kolam_on: Rc<Cell<bool>>,
    action: Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>,
    provider: CssProvider,
    level: Cell<u8>,
    voice_on: Cell<bool>,
    update_words: Cell<bool>,
    label_w: Cell<i32>,
    tabs_wish: Cell<i32>,
    refit_pending: Cell<bool>,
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

        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("vaanam-topbar");
        root.set_hexpand(true);
        root.set_vexpand(false);
        a11y::part(&root, gtk4::AccessibleRole::Toolbar, "Top row");

        let row = gtk4::Box::new(Orientation::Horizontal, 0);
        row.set_hexpand(true);
        row.set_vexpand(false);

        let left = gtk4::Box::new(Orientation::Horizontal, 0);
        left.set_valign(Align::Center);

        let spacer = gtk4::Box::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);

        let label = Label::new(Some(&spaced_label(theme.name)));
        label.add_css_class("topbar-sky");
        label.set_valign(Align::Center);
        a11y::name(&label, &format!("Sky: {}", a11y::unspaced(theme.name)));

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
            if id == "kolam" {
                a11y::pressed(&area, kolam_on.get());
            }
            let action_btn = action.clone();
            a11y::button(&area, name_for(id), move || {
                fire_action(&action_btn, id);
            });
            a11y::note(&area, &tooltip_for(id, crate::os::is_mac()));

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

            let focus = EventControllerFocus::new();
            let hovered_fenter = hovered.clone();
            let area_fenter = area.clone();
            focus.connect_enter(move |_c| {
 crate::crash::guard("enter", || {
                hovered_fenter.set(true);
                area_fenter.queue_draw();
            });
});
            let hovered_fleave = hovered.clone();
            let area_fleave = area.clone();
            focus.connect_leave(move |_c| {
 crate::crash::guard("leave", || {
                hovered_fleave.set(false);
                area_fleave.queue_draw();
            });
});
            area.add_controller(focus);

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
        a11y::role(&pill, gtk4::AccessibleRole::Button);
        let action_pill = action.clone();
        a11y::button(&pill, "Update Vaanam", move || {
            fire_action(&action_pill, "update");
        });
        let press = GestureClick::new();
        press.set_button(1);
        let action_pill = action.clone();
        press.connect_released(move |_g, _n, _x, _y| {
            crate::crash::guard("update", || fire_action(&action_pill, "update"));
        });
        pill.add_controller(press);

        row.append(&left);
        row.append(&spacer);
        row.append(&pill);
        row.append(&label);
        row.append(&buttons_box);

        let area = DrawingArea::new();
        area.set_content_height(1);
        area.set_hexpand(true);
        area.set_can_focus(false);
        a11y::silent(&area);

        root.append(&row);
        root.append(&area);

        let bar = Rc::new(TopBar {
            root,
            row,
            left,
            label,
            pill,
            buttons,
            accent,
            kolam_on,
            action,
            provider,
            level: Cell::new(0),
            voice_on: Cell::new(false),
            update_words: Cell::new(false),
            label_w: Cell::new(0),
            tabs_wish: Cell::new(0),
            refit_pending: Cell::new(false),
        });
        bar.measure_label();
        bar.set_voice_visible(false);
        {
            let weak = Rc::downgrade(&bar);
            area.connect_resize(move |_a, _w, _h| {
                crate::crash::guard("resize", || {
                    if let Some(bar) = weak.upgrade() {
                        bar.refit();
                    }
                });
            });
        }
        bar
    }

    pub fn widget(&self) -> gtk4::Box {
        self.root.clone()
    }

    pub fn set_tabs(self: &Rc<Self>, strip: &impl IsA<gtk4::Widget>, room: &gtk4::Adjustment) {
        self.left.append(strip);
        let wish = ((room.upper() + 40.0) as i32).min(420);
        self.tabs_wish.set(wish);
        let weak = Rc::downgrade(self);
        room.connect_upper_notify(move |r| {
            crate::crash::guard("upper_notify", || {
                if let Some(bar) = weak.upgrade() {
                    let wish = ((r.upper() + 40.0) as i32).min(420);
                    bar.tabs_wish.set(wish);
                    bar.refit();
                }
            });
        });
        self.refit();
    }

    fn measure_label(&self) {
        let w = self.label.measure(gtk4::Orientation::Horizontal, -1).1;
        if w > 0 {
            self.label_w.set(w);
        }
    }

    fn apply_level(&self) {
        let level = self.level.get();
        self.label.set_visible(level == 0);
        for b in &self.buttons {
            let old = match b.id {
                "voice" => self.voice_on.get(),
                "update" => !self.update_words.get(),
                _ => true,
            };
            b.area.set_visible(old && shown_at(b.id, level));
            if b.id == "kolam" {
                let w = if level <= 1 { KOLAM_W } else { 30 };
                b.area.set_content_width(w);
            }
        }
    }

    fn needs(&self) -> [i32; 6] {
        let label_w = self.label_w.get();
        let pill_w = if self.pill.is_visible() {
            self.pill.measure(gtk4::Orientation::Horizontal, -1).1
        } else {
            0
        };
        let mut needs = [0i32; 6];
        for level in 0..=MOST {
            let mut n = 0;
            if level == 0 {
                n += label_w;
            }
            n += pill_w;
            for b in &self.buttons {
                if !shown_at(b.id, level) {
                    continue;
                }
                let old = match b.id {
                    "voice" => self.voice_on.get(),
                    "update" => !self.update_words.get(),
                    _ => true,
                };
                if !old {
                    continue;
                }
                let w = if b.id == "kolam" {
                    if level <= 1 { KOLAM_W } else { 30 }
                } else {
                    b.area.content_width()
                };
                n += w;
            }
            needs[level as usize] = n;
        }
        needs
    }

    fn do_refit(&self) {
        let width = self.row.width();
        if width <= 0 {
            return;
        }
        let tabs = self.tabs_wish.get();
        let needs = self.needs();
        let level = level_for(width, tabs, &needs);
        if level != self.level.get() {
            self.level.set(level);
            self.apply_level();
        }
    }

    pub fn refit(self: &Rc<Self>) {
        if self.refit_pending.get() {
            return;
        }
        self.refit_pending.set(true);
        let weak = Rc::downgrade(self);
        crate::timers::idle_add_local_once(move || {
            if let Some(bar) = weak.upgrade() {
                bar.refit_pending.set(false);
                bar.do_refit();
            }
        });
    }

    pub fn connect_action<F: Fn(&str) + 'static>(&self, f: F) {
        let cb: Rc<dyn Fn(&str)> = Rc::new(f);
        *self.action.borrow_mut() = Some(cb);
    }

    pub fn set_theme(&self, theme: &'static Theme) {
        self.kolam_on.set(crate::is_kolam(theme.name));
        self.accent.set(hex_rgb(theme.accent));
        self.label.set_text(&spaced_label(theme.name));
        a11y::name(&self.label, &format!("Sky: {}", a11y::unspaced(theme.name)));
        crate::omarchy::style(&self.provider, &build_css(theme));
        self.measure_label();
        for b in &self.buttons {
            if b.id == "kolam" {
                a11y::pressed(&b.area, self.kolam_on.get());
            }
            b.area.queue_draw();
        }
    }

    /// The update button: words = there is something to do, None = only the small arrow.
    pub fn set_update(&self, words: Option<&str>, tip: &str, busy: bool) {
        self.pill.set_text(words.unwrap_or(""));
        self.pill.set_visible(words.is_some());
        self.pill.set_tooltip_text(Some(tip));
        a11y::name(&self.pill, "Update Vaanam");
        a11y::note(&self.pill, tip);
        if busy {
            self.pill.add_css_class("topbar-update-busy");
        } else {
            self.pill.remove_css_class("topbar-update-busy");
        }
        self.update_words.set(words.is_some());
        for b in self.buttons.iter().filter(|b| b.id == "update") {
            b.area.set_tooltip_text(Some(tip));
        }
        self.apply_level();
    }

    pub fn set_voice_visible(&self, on: bool) {
        self.voice_on.set(on);
        self.apply_level();
    }

    /// Set the tooltip of each button again from the key table.
    pub fn refresh_tips(&self) {
        let mac = crate::os::is_mac();
        for b in &self.buttons {
            if b.id == "update" {
                continue;
            }
            b.area.set_tooltip_text(Some(&tooltip_for(b.id, mac)));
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
            "TOPBAR shown={} sky=\"{}\" buttons={} level={}",
            shown,
            sky,
            ids.join(","),
            self.level.get()
        )
    }
}

fn fire_action(action: &Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>, id: &str) {
    let cb = action.borrow().clone();
    if let Some(f) = cb {
        f(id);
    }
}

fn name_for(id: &str) -> &'static str {
    match id {
        "ssh" => "Connect with SSH",
        "voice" => "Voice command",
        "palette" => "Search everything",
        "starmap" => "Star map",
        "next-sky" => "Next sky",
        "update" => "Update Vaanam",
        "toggle-hud" => "Side panel",
        "kolam" => "Kolam mode",
        "settings" => "Settings",
        "shortcuts" => "Keyboard shortcuts",
        _ => "",
    }
}

/// The kolam button: a small loop kolam around four dots, and the word. Filled while the mode is on.
fn draw_kolam(cr: &cairo::Context, w: i32, h: i32, hover: bool, on: bool, accent: [f64; 3]) {
    let (w, h) = (w as f64, h as f64);
    let narrow = w < 70.0;
    let (fill, ink) = match (on, hover) {
        (true, _) => (0.24, 1.0),
        (false, true) => (0.13, 0.95),
        (false, false) => (0.05, 0.72),
    };
    let c = if on || hover { accent } else { [1.0, 1.0, 1.0] };
    cr.set_source_rgba(c[0], c[1], c[2], fill);
    if narrow {
        cr.arc(w / 2.0, h / 2.0, 13.0, 0.0, TAU);
        let _ = cr.fill();
    } else {
        let (r, x0, y0, x1) = (13.0, 1.0, h / 2.0 - 13.0, w - 1.0);
        cr.new_sub_path();
        cr.arc(x1 - r, y0 + r, r, -PI / 2.0, PI / 2.0);
        cr.arc(x0 + r, y0 + r, r, PI / 2.0, 3.0 * PI / 2.0);
        cr.close_path();
        let _ = cr.fill();
    }
    // one line: crossing in the middle, a loop around each of the four dots
    let (cx, cy, s) = if narrow {
        (w / 2.0, h / 2.0, 3.6)
    } else {
        (18.0, h / 2.0, 3.6)
    };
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
    if !narrow {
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

    #[test]
    fn shown_at_levels() {
        for id in button_ids(true) {
            assert!(shown_at(id, 0), "{} hidden at level 0", id);
        }
        for id in button_ids(true) {
            let expected = matches!(id, "palette" | "toggle-hud");
            assert_eq!(shown_at(id, MOST), expected, "{} at level {}", id, MOST);
        }
    }

    #[test]
    fn level_for_cases() {
        let needs = [430, 300, 246, 186, 126, 66];
        assert_eq!(level_for(1400, 200, &needs), 0);
        assert_eq!(level_for(520, 300, &needs), 3);
        assert_eq!(level_for(100, 420, &needs), 5);
    }

    #[test]
    fn names_for_buttons() {
        assert_eq!(name_for("ssh"), "Connect with SSH");
        assert_eq!(name_for("voice"), "Voice command");
        assert_eq!(name_for("palette"), "Search everything");
        assert_eq!(name_for("starmap"), "Star map");
        assert_eq!(name_for("next-sky"), "Next sky");
        assert_eq!(name_for("update"), "Update Vaanam");
        assert_eq!(name_for("toggle-hud"), "Side panel");
        assert_eq!(name_for("kolam"), "Kolam mode");
        assert_eq!(name_for("settings"), "Settings");
        assert_eq!(name_for("shortcuts"), "Keyboard shortcuts");
        assert_eq!(name_for("nope"), "");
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
