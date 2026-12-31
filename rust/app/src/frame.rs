//! Window frame for the Rust window: no system title bar, round corners, quiet window buttons.
//! The top row of the app is the drag handle; the window buttons are an overlay child.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk4::glib::prelude::*;
use gtk4::prelude::*;
use gtk4::{self, cairo, Align, CssProvider, DrawingArea, EventControllerMotion, GestureClick, Orientation, PackType};

use crate::a11y;

const CORNER: f64 = 14.0;
const BTN_HIT: i32 = 26;
const BTN_DOT: f64 = 7.0;
const BTN_COUNT_ROOM: i32 = 26;
const ROOM_PAD: i32 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    Close,
    Minimize,
    Maximize,
}

impl Btn {
    fn id(self) -> &'static str {
        match self {
            Btn::Close => "close",
            Btn::Minimize => "minimize",
            Btn::Maximize => "maximize",
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Btn::Close => "Close",
            Btn::Minimize => "Minimise",
            Btn::Maximize => "Maximise",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutSpec {
    start: Vec<Btn>,
    end: Vec<Btn>,
}

impl LayoutSpec {
    fn empty() -> Self {
        LayoutSpec {
            start: Vec::new(),
            end: Vec::new(),
        }
    }

    fn side(&self, side: Side) -> &[Btn] {
        match side {
            Side::Start => &self.start,
            Side::End => &self.end,
        }
    }

    #[cfg(test)]
    fn all(&self) -> Vec<Btn> {
        let mut out = self.start.clone();
        out.extend(self.end.iter().copied());
        out
    }
}

struct Button {
    id: &'static str,
    area: DrawingArea,
}

pub struct Frame {
    own: bool,
    system_bar: bool,
    controls: gtk4::Box,
    buttons: RefCell<Vec<Button>>,
    accent: Cell<[f64; 3]>,
    corner: Cell<f64>,
    corner_cb: RefCell<Option<Rc<dyn Fn(f64)>>>,
    side: Cell<Side>,
    layout: RefCell<LayoutSpec>,
    active: Rc<Cell<bool>>,
    group_hovered: Rc<Cell<bool>>,
    hovered: Rc<Cell<Option<usize>>>,
    provider: CssProvider,
    weak_self: Weak<Frame>,
    _titlebar: Option<gtk4::Box>,
}

impl Frame {
    /// Call before the window is shown. `overlay` = the root child of the window,
    /// `system_bar` = true keeps the bar of the system (then only wraps, everything else does nothing).
    pub fn new(win: &gtk4::ApplicationWindow, overlay: &gtk4::Overlay, system_bar: bool) -> Rc<Self> {
        let provider = CssProvider::new();
        crate::omarchy::style(&provider, CSS);
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 2,
            );
        }

        let controls = gtk4::Box::new(Orientation::Horizontal, 0);
        controls.set_valign(Align::Start);
        controls.set_margin_top(10);
        controls.set_margin_bottom(10);
        controls.set_margin_start(10);
        controls.set_margin_end(10);

        let active = Rc::new(Cell::new(win.is_active()));
        let group_hovered = Rc::new(Cell::new(false));
        let hovered = Rc::new(Cell::new(None));

        let frame = Rc::new_cyclic(|weak| Frame {
            own: !system_bar,
            system_bar,
            controls,
            buttons: RefCell::new(Vec::new()),
            accent: Cell::new([0.36, 1.0, 0.78]),
            corner: Cell::new(if system_bar { 0.0 } else { CORNER }),
            corner_cb: RefCell::new(None),
            side: Cell::new(Side::End),
            layout: RefCell::new(LayoutSpec::empty()),
            active: active.clone(),
            group_hovered: group_hovered.clone(),
            hovered: hovered.clone(),
            provider,
            weak_self: weak.clone(),
            _titlebar: None,
        });

        if system_bar {
            return frame;
        }

        // Empty hidden titlebar: GTK keeps client-side shadow and resize borders.
        let bar = gtk4::Box::new(Orientation::Vertical, 0);
        bar.set_visible(false);
        bar.set_size_request(0, 0);
        win.set_titlebar(Some(&bar));

        win.add_css_class("vaanam-own");
        overlay.add_css_class("vaanam-root");
        overlay.set_overflow(gtk4::Overflow::Hidden);

        // The hidden titlebar is kept alive by the window; store it for clarity.
        let frame = Rc::new_cyclic(|weak| Frame {
            own: true,
            system_bar: false,
            controls: frame.controls.clone(),
            buttons: RefCell::new(Vec::new()),
            accent: Cell::new([0.36, 1.0, 0.78]),
            corner: Cell::new(CORNER),
            corner_cb: RefCell::new(None),
            side: Cell::new(Side::End),
            layout: RefCell::new(LayoutSpec::empty()),
            active: active.clone(),
            group_hovered: group_hovered.clone(),
            hovered: hovered.clone(),
            provider: frame.provider.clone(),
            weak_self: weak.clone(),
            _titlebar: Some(bar),
        });

        // Controls are an overlay child. On Mac they sit at the start side.
        let mac = crate::os::is_mac();
        if mac {
            frame.controls.set_halign(Align::Start);
            frame.controls.set_margin_start(8);
            frame.controls.set_margin_top(8);
            frame.controls.set_margin_end(8);
            frame.controls.set_margin_bottom(8);
            frame.side.set(Side::Start);
        } else {
            frame.controls.set_halign(Align::End);
            frame.controls.set_margin_start(10);
            frame.controls.set_margin_top(10);
            frame.controls.set_margin_end(10);
            frame.controls.set_margin_bottom(10);
            frame.side.set(Side::End);
        }
        overlay.add_overlay(&frame.controls);

        // Group hover: all buttons show their sign while the pointer is over the group.
        let motion = EventControllerMotion::new();
        let gh_enter = frame.group_hovered.clone();
        let hovered_enter = frame.hovered.clone();
        let weak_enter = Rc::downgrade(&frame);
        motion.connect_enter(move |_c, _x, _y| {
 crate::crash::guard("enter", || {
            gh_enter.set(true);
            hovered_enter.set(None);
            if let Some(f) = weak_enter.upgrade() {
                f.queue_buttons();
            }
        });
});
        let gh_leave = frame.group_hovered.clone();
        let hovered_leave = frame.hovered.clone();
        let weak_leave = Rc::downgrade(&frame);
        motion.connect_leave(move |_c| {
 crate::crash::guard("leave", || {
            gh_leave.set(false);
            hovered_leave.set(None);
            if let Some(f) = weak_leave.upgrade() {
                f.queue_buttons();
            }
        });
});
        frame.controls.add_controller(motion);

        // Window focus changes the button alpha.
        let weak_active = Rc::downgrade(&frame);
        win.connect_notify_local(Some("is-active"), move |w, _| {
 crate::crash::guard("notify_local", || {
            if let Some(f) = weak_active.upgrade() {
                f.active.set(w.is_active());
                f.queue_buttons();
            }
        });
});

        // Maximised / fullscreen / tiled change the corner radius.
        let weak_state = Rc::downgrade(&frame);
        win.connect_notify_local(Some("maximized"), move |w, _| {
 crate::crash::guard("notify_local", || {
            if let Some(f) = weak_state.upgrade() {
                f.update_corner(w);
            }
        });
});
        let weak_state = Rc::downgrade(&frame);
        win.connect_notify_local(Some("fullscreen"), move |w, _| {
 crate::crash::guard("notify_local", || {
            if let Some(f) = weak_state.upgrade() {
                f.update_corner(w);
            }
        });
});
        let weak_state = Rc::downgrade(&frame);
        win.connect_notify_local(Some("css-classes"), move |w, _| {
 crate::crash::guard("notify_local", || {
            if let Some(f) = weak_state.upgrade() {
                f.update_corner(w);
            }
        });
});

        // Decoration layout: read once and on change.
        if let Some(settings) = gtk4::Settings::default() {
            let layout = settings
                .property_value("gtk-decoration-layout")
                .get::<String>()
                .unwrap_or_default();
            frame.apply_layout(&layout);

            let weak_layout = Rc::downgrade(&frame);
            settings.connect_notify_local(Some("gtk-decoration-layout"), move |s, _| {
 crate::crash::guard("notify_local", || {
                if let Some(f) = weak_layout.upgrade() {
                    let layout = s
                        .property_value("gtk-decoration-layout")
                        .get::<String>()
                        .unwrap_or_default();
                    f.apply_layout(&layout);
                }
            });
});
        } else {
            frame.apply_layout(":minimize,maximize,close");
        }

        // Mac: native window controls when available, else our own at the start side.
        if mac {
            frame.build_mac_controls();
        }

        frame.update_corner(win);
        frame
    }

    /// Put `row` (the top bar) into a gtk4::WindowHandle: drag moves the window,
    /// double click makes it large, right click opens the window menu.
    pub fn handle(&self, row: &impl IsA<gtk4::Widget>) -> gtk4::WindowHandle {
        let handle = gtk4::WindowHandle::new();
        handle.set_child(Some(row));
        handle.set_hexpand(true);
        handle.set_vexpand(false);
        handle
    }

    /// The window buttons (close, minimise, maximise) as an overlay child,
    /// top right (top left on a Mac).
    pub fn controls(&self) -> &gtk4::Box {
        &self.controls
    }

    /// Corner radius now, in logical px: 14, or 0 when maximised, tiled or full screen.
    pub fn connect_corner<F: Fn(f64) + 'static>(&self, f: F) {
        let cb: Rc<dyn Fn(f64)> = Rc::new(f);
        *self.corner_cb.borrow_mut() = Some(cb);
        let c = self.corner.get();
        if let Some(cb) = self.corner_cb.borrow().clone() {
            cb(c);
        }
    }

    pub fn corner(&self) -> f64 {
        self.corner.get()
    }

    /// Room in px that the top row must leave free at its start / end for the buttons: (start, end).
    pub fn room(&self) -> (i32, i32) {
        if self.system_bar {
            return (0, 0);
        }
        let n = self.buttons.borrow().len() as i32;
        let room = n * BTN_COUNT_ROOM + ROOM_PAD;
        match self.side.get() {
            Side::Start => (room, 0),
            Side::End => (0, room),
        }
    }

    pub fn set_accent(&self, hex: &str) {
        self.accent.set(hex_rgb(hex));
        self.queue_buttons();
    }

    pub fn state_line(&self) -> String {
        let ids: Vec<&str> = self.buttons.borrow().iter().map(|b| b.id).collect();
        let side = match self.side.get() {
            Side::Start => "start",
            Side::End => "end",
        };
        format!(
            "FRAME own={} corner={} maximized={} side={} buttons={}",
            self.own,
            self.corner() as i32,
            self.corner() == 0.0,
            side,
            ids.join(",")
        )
    }

    fn queue_buttons(&self) {
        let areas: Vec<DrawingArea> = {
            let b = self.buttons.borrow();
            b.iter().map(|x| x.area.clone()).collect()
        };
        for a in areas {
            a.queue_draw();
        }
    }

    fn update_corner(&self, win: &gtk4::ApplicationWindow) {
        if self.system_bar {
            return;
        }
        let tiled = win
            .css_classes()
            .iter()
            .any(|c| c.as_str().starts_with("tiled"));
        let c = if win.is_maximized() || win.is_fullscreen() || tiled {
            0.0
        } else {
            CORNER
        };
        if (self.corner.get() - c).abs() > 0.01 {
            self.corner.set(c);
            let cb = self.corner_cb.borrow().clone();
            if let Some(cb) = cb {
                cb(c);
            }
        }
    }

    fn apply_layout(&self, text: &str) {
        let spec = parse_layout(text);
        let side = if crate::os::is_mac() {
            Side::Start
        } else {
            Side::End
        };
        self.side.set(side);
        *self.layout.borrow_mut() = spec.clone();

        // Remove old children without holding a borrow across GTK calls.
        let _old = self.buttons.replace(Vec::new());
        while let Some(child) = self.controls.first_child() {
            child.unparent();
        }

        let mut new_buttons = Vec::new();
        let list = spec.side(side);
        for (idx, btn) in list.iter().copied().enumerate() {
            let area = self.make_button(btn, idx);
            self.controls.append(&area);
            new_buttons.push(Button {
                id: btn.id(),
                area,
            });
        }
        self.buttons.replace(new_buttons);
        self.queue_buttons();
    }

    fn build_mac_controls(&self) {
        let wc = gtk4::WindowControls::new(PackType::Start);
        if wc.find_property("use-native-controls").is_some() {
            wc.set_property("use-native-controls", true);
            self.controls.append(&wc);
            self.buttons.replace(Vec::new());
            return;
        }
        // No native property: our own buttons at the start side.
        self.apply_layout("close,minimize,maximize:");
    }

    fn make_button(&self, btn: Btn, idx: usize) -> DrawingArea {
        let area = DrawingArea::new();
        area.set_content_width(BTN_HIT);
        area.set_content_height(BTN_HIT);
        area.set_valign(Align::Center);
        area.set_cursor_from_name(Some("pointer"));
        area.set_focusable(false);
        area.set_focus_on_click(false);
        area.set_tooltip_text(Some(btn.tooltip()));
        area.set_accessible_role(gtk4::AccessibleRole::Button);
        area.update_property(&[gtk4::accessible::Property::Label(btn.tooltip())]);
        let weak_btn = self.weak_self.clone();
        a11y::button(&area, btn.tooltip(), move || {
            if let Some(f) = weak_btn.upgrade() {
                f.fire_button(btn);
            }
        });

        let group = self.group_hovered.clone();
        let hovered = self.hovered.clone();
        let accent = self.accent.clone();
        let active = self.active.clone();
        let id = btn.id();
        area.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
            draw_button(cr, w, h, id, &group, &hovered, idx, &accent, &active);
        });
});

        let motion = EventControllerMotion::new();
        let h_enter = self.hovered.clone();
        let weak_enter = self.weak_self.clone();
        motion.connect_enter(move |_c, _x, _y| {
 crate::crash::guard("enter", || {
            h_enter.set(Some(idx));
            if let Some(f) = weak_enter.upgrade() {
                f.queue_buttons();
            }
        });
});
        let h_leave = self.hovered.clone();
        let weak_leave = self.weak_self.clone();
        motion.connect_leave(move |_c| {
 crate::crash::guard("leave", || {
            if h_leave.get() == Some(idx) {
                h_leave.set(None);
            }
            if let Some(f) = weak_leave.upgrade() {
                f.queue_buttons();
            }
        });
});
        area.add_controller(motion);

        let click = GestureClick::new();
        click.set_button(1);
        let weak_click = self.weak_self.clone();
        click.connect_released(move |_g, _n, _x, _y| {
 crate::crash::guard("released", || {
            if let Some(f) = weak_click.upgrade() {
                f.fire_button(btn);
            }
        });
});
        area.add_controller(click);

        area
    }

    fn fire_button(&self, btn: Btn) {
        // The window is found from the controls widget.
        let root = self.controls.root();
        let win = root.and_then(|r| r.downcast::<gtk4::ApplicationWindow>().ok());
        if let Some(win) = win {
            match btn {
                Btn::Close => win.close(),
                Btn::Minimize => win.minimize(),
                Btn::Maximize => {
                    if win.is_maximized() {
                        win.unmaximize();
                    } else {
                        win.maximize();
                    }
                }
            }
        }
    }
}

fn draw_button(
    cr: &cairo::Context,
    w: i32,
    h: i32,
    id: &str,
    group_hovered: &Rc<Cell<bool>>,
    hovered: &Rc<Cell<Option<usize>>>,
    idx: usize,
    accent: &Cell<[f64; 3]>,
    active: &Rc<Cell<bool>>,
) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    let is_hover = hovered.get() == Some(idx);
    let group = group_hovered.get();
    let alpha = if active.get() { 1.0 } else { 0.12 };

    if is_hover {
        let (r, g, b) = if id == "close" {
            (1.0, 0.42, 0.50)
        } else {
            let a = accent.get();
            (a[0], a[1], a[2])
        };
        cr.set_source_rgba(r, g, b, 0.45 * alpha);
        let _ = cr.arc(cx, cy, BTN_DOT, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
    }

    if !group && !is_hover {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22 * alpha);
        let _ = cr.arc(cx, cy, 2.2, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        return;
    }

    let (r, g, b) = if is_hover {
        (1.0, 1.0, 1.0)
    } else {
        (1.0, 1.0, 1.0)
    };
    cr.set_source_rgba(r, g, b, 0.80 * alpha);
    cr.set_line_width(1.4);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);

    match id {
        "close" => {
            let d = 3.2;
            let _ = cr.move_to(cx - d, cy - d);
            let _ = cr.line_to(cx + d, cy + d);
            let _ = cr.stroke();
            let _ = cr.move_to(cx + d, cy - d);
            let _ = cr.line_to(cx - d, cy + d);
            let _ = cr.stroke();
        }
        "minimize" => {
            let _ = cr.move_to(cx - 4.0, cy);
            let _ = cr.line_to(cx + 4.0, cy);
            let _ = cr.stroke();
        }
        "maximize" => {
            let _ = cr.rectangle(cx - 3.5, cy - 3.5, 7.0, 7.0);
            let _ = cr.stroke();
        }
        _ => {}
    }
}

fn parse_layout(text: &str) -> LayoutSpec {
    let mut spec = LayoutSpec::empty();
    let mut parts = text.splitn(2, ':');
    let left = parts.next().unwrap_or("");
    let right = parts.next().unwrap_or("");
    for word in left.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(b) = parse_btn(word) {
            spec.start.push(b);
        }
    }
    for word in right.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(b) = parse_btn(word) {
            spec.end.push(b);
        }
    }
    spec
}

fn parse_btn(word: &str) -> Option<Btn> {
    match word {
        "close" => Some(Btn::Close),
        "minimize" => Some(Btn::Minimize),
        "maximize" => Some(Btn::Maximize),
        _ => None,
    }
}

fn hex_rgb(hex: &str) -> [f64; 3] {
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

const CSS: &str = r#"
window.vaanam-own {
    background: transparent;
    border-radius: 14px;
    box-shadow: 0 18px 50px rgba(0,0,0,0.45), 0 0 0 1px rgba(255,255,255,0.08);
    outline: none;
}
window.vaanam-own.maximized,
window.vaanam-own.fullscreen,
window.vaanam-own.tiled,
window.vaanam-own.tiled-top,
window.vaanam-own.tiled-left,
window.vaanam-own.tiled-right,
window.vaanam-own.tiled-bottom {
    border-radius: 0;
    box-shadow: none;
}
window.vaanam-own > * {
    background: transparent;
}
.vaanam-root {
    border-radius: 14px;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_layout_end_buttons() {
        let s = parse_layout(":minimize,maximize,close");
        assert_eq!(s.start, vec![]);
        assert_eq!(s.end, vec![Btn::Minimize, Btn::Maximize, Btn::Close]);
    }

    #[test]
    fn parse_layout_start_buttons() {
        let s = parse_layout("close,minimize,maximize:");
        assert_eq!(s.start, vec![Btn::Close, Btn::Minimize, Btn::Maximize]);
        assert_eq!(s.end, vec![]);
    }

    #[test]
    fn parse_layout_unknown_ignored() {
        let s = parse_layout("icon,menu:minimize,foo,maximize,close");
        assert_eq!(s.start, vec![]);
        assert_eq!(s.end, vec![Btn::Minimize, Btn::Maximize, Btn::Close]);
    }

    #[test]
    fn parse_layout_missing_colon() {
        let s = parse_layout("minimize,maximize,close");
        assert_eq!(s.start, vec![Btn::Minimize, Btn::Maximize, Btn::Close]);
        assert_eq!(s.end, vec![]);
    }

    #[test]
    fn parse_layout_empty() {
        let s = parse_layout("");
        assert_eq!(s.start, vec![]);
        assert_eq!(s.end, vec![]);
    }

    #[test]
    fn parse_layout_empty_sides() {
        let s = parse_layout(":");
        assert_eq!(s.start, vec![]);
        assert_eq!(s.end, vec![]);
    }

    #[test]
    fn parse_layout_whitespace() {
        let s = parse_layout(" close , minimize : maximize , close ");
        assert_eq!(s.start, vec![Btn::Close, Btn::Minimize]);
        assert_eq!(s.end, vec![Btn::Maximize, Btn::Close]);
    }

    #[test]
    fn room_from_count() {
        let n = 3;
        let room = n * BTN_COUNT_ROOM + ROOM_PAD;
        assert_eq!(room, 92);
    }

    #[test]
    fn hex_rgb_parses() {
        let c = hex_rgb("#ffa24a");
        assert!((c[0] - 1.0).abs() < 1e-9);
        assert!((c[1] - 162.0 / 255.0).abs() < 1e-9);
        assert!((c[2] - 74.0 / 255.0).abs() < 1e-9);
        assert_eq!(hex_rgb("zzz"), [0.36, 1.0, 0.78]);
    }

    #[test]
    fn btn_ids_and_tooltips() {
        assert_eq!(Btn::Close.id(), "close");
        assert_eq!(Btn::Minimize.id(), "minimize");
        assert_eq!(Btn::Maximize.id(), "maximize");
        assert_eq!(Btn::Close.tooltip(), "Close");
        assert_eq!(Btn::Minimize.tooltip(), "Minimise");
        assert_eq!(Btn::Maximize.tooltip(), "Maximise");
    }

    #[test]
    fn layout_all_order() {
        let s = parse_layout("close:minimize,maximize");
        assert_eq!(s.all(), vec![Btn::Close, Btn::Minimize, Btn::Maximize]);
    }
}
