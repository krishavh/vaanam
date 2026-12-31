//! Tab strip widget for the Vaanam window: soft pill, mood signs, rename, drag and drop.

use crate::a11y;
use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{gdk, pango};
use gtk4::cairo;

const TAB_CLASS: &str = "vaanam-tab";
const TAB_ACTIVE_CLASS: &str = "vaanam-tab-active";
const TAB_HOVER_CLASS: &str = "vaanam-tab-hover";
const STRIP_CLASS: &str = "vaanam-tabstrip";
const CLOSE_CLASS: &str = "vaanam-tab-close";
const NEW_CLASS: &str = "vaanam-tab-new";
const RENAME_CLASS: &str = "vaanam-tab-rename";
const LOG_CLASS: &str = "vaanam-tab-log";

const GOOD_COLOR: &str = "#7fe0a8";
const BAD_COLOR: &str = "#ff6b7f";
const SIGN_SIZE: i32 = 12;
const CLOSE_SIZE: i32 = 18;
const TAB_HEIGHT: i32 = 28;
const STRIP_PAD: i32 = 4;

thread_local! {
    static CSS_PROVIDER: RefCell<Option<gtk4::CssProvider>> = RefCell::new(None);
}

fn install_css(display: &gdk::Display) {
    CSS_PROVIDER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let p = gtk4::CssProvider::new();
            gtk4::style_context_add_provider_for_display(
                display,
                &p,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            let css = format!(
                ".{strip} {{ background-color: rgba(8,10,20,0.42); border-radius: 12px; padding: {pad}px; }}\n\
                 .{tab} {{ border-radius: 9px; min-height: {h}px; padding: 0 6px 0 10px; background-color: transparent; transition: background-color 140ms ease; }}\n\
                 .{tab}:hover {{ background-color: rgba(255,255,255,0.05); }}\n\
                 .{tab}:drop(active) {{ box-shadow: none; border: none; outline: none; }}\n\
                 .{tab}.{active} {{ background-color: rgba(255,255,255,0.10); }}\n\
                 .{close} {{ border-radius: 9px; min-width: {cs}px; min-height: {cs}px; padding: 0; background: transparent; border: none; box-shadow: none; outline: none; }}\n\
                 .{close}:hover {{ background-color: rgba(255,255,255,0.10); }}\n\
                 .{new} {{ border-radius: 9px; min-width: {h}px; min-height: {h}px; padding: 0; background: transparent; border: none; box-shadow: none; outline: none; }}\n\
                 .{new}:hover {{ background-color: rgba(255,255,255,0.08); }}\n\
                 .{rename} {{ min-height: {h}px; padding: 0 4px; border-radius: 6px; background-color: rgba(0,0,0,0.35); color: #ffffff; border: 1px solid rgba(255,255,255,0.18); }}\n\
                 .{log} {{ font-size: 8px; font-weight: bold; opacity: 0.75; padding: 0 3px; }}\n",
                strip = STRIP_CLASS,
                tab = TAB_CLASS,
                active = TAB_ACTIVE_CLASS,
                close = CLOSE_CLASS,
                new = NEW_CLASS,
                rename = RENAME_CLASS,
                log = LOG_CLASS,
                pad = STRIP_PAD,
                h = TAB_HEIGHT,
                cs = CLOSE_SIZE,
            );
            crate::omarchy::style(&p, &css);
            *slot = Some(p);
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    Idle,
    Running { frac: Option<f32> },
    Good,
    Bad,
    Bell,
}

impl Mood {
    fn is_idle(self) -> bool {
        matches!(self, Mood::Idle)
    }
    fn is_running_unknown(self) -> bool {
        matches!(self, Mood::Running { frac: None })
    }
    fn is_good(self) -> bool {
        matches!(self, Mood::Good)
    }
    fn is_bad(self) -> bool {
        matches!(self, Mood::Bad)
    }
    fn is_bell(self) -> bool {
        matches!(self, Mood::Bell)
    }
}

fn fill(cr: &cairo::Context) {
    if let Err(e) = cr.fill() {
        eprintln!("tabview: cairo fill: {}", e);
    }
}

fn stroke(cr: &cairo::Context) {
    if let Err(e) = cr.stroke() {
        eprintln!("tabview: cairo stroke: {}", e);
    }
}

pub(crate) fn hex_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0))
}

fn max_chars_for(n_tabs: usize) -> usize {
    if n_tabs > 14 {
        8
    } else if n_tabs > 8 {
        14
    } else {
        22
    }
}

pub(crate) fn ellipsize_middle(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max || max == 0 {
        return s.to_string();
    }
    if max == 1 {
        return "\u{2026}".to_string();
    }
    let keep = max - 1;
    let left = keep / 2;
    let right = keep - left;
    let mut out = String::with_capacity(max);
    for c in chars.iter().take(left) {
        out.push(*c);
    }
    out.push('\u{2026}');
    for c in chars.iter().skip(chars.len() - right) {
        out.push(*c);
    }
    out
}

fn order_after_move(order: &[usize], dragged: usize, target: usize, before: bool) -> Vec<usize> {
    if dragged == target {
        return order.to_vec();
    }
    let mut out: Vec<usize> = order.iter().copied().filter(|id| *id != dragged).collect();
    let pos = out.iter().position(|id| *id == target);
    match pos {
        Some(idx) => {
            let insert = if before { idx } else { idx + 1 };
            out.insert(insert.min(out.len()), dragged);
        }
        None => out.push(dragged),
    }
    out
}

fn order_with(order: &[usize], id: usize, index: usize) -> Vec<usize> {
    if !order.contains(&id) {
        return order.to_vec();
    }
    let mut out: Vec<usize> = order.iter().copied().filter(|x| *x != id).collect();
    let at = index.min(out.len());
    out.insert(at, id);
    out
}

fn drop_place(x: f64, width: f64) -> bool {
    x < width / 2.0
}

fn dropped_outside(left_ms_ago: Option<u128>) -> bool {
    match left_ms_ago {
        Some(ms) => ms > 150,
        None => false,
    }
}

fn mood_text(mood: Mood) -> String {
    match mood {
        Mood::Idle => "idle".to_string(),
        Mood::Running { frac: Some(f) } => format!("running {:.2}", f),
        Mood::Running { frac: None } => "running".to_string(),
        Mood::Good => "good".to_string(),
        Mood::Bad => "bad".to_string(),
        Mood::Bell => "bell".to_string(),
    }
}

/// Words a screen reader says for a tab: title, then the mood, then ssh, then the log.
fn tab_words(title: &str, mood: Mood, ssh: bool, log: bool) -> String {
    let name = if title.chars().any(|c| c.is_alphanumeric()) {
        title.to_string()
    } else {
        match title.trim() {
            "~" => "home folder".to_string(),
            "/" => "top folder".to_string(),
            _ => "tab".to_string(),
        }
    };
    let mut parts: Vec<String> = vec![name];
    match mood {
        Mood::Idle => {}
        Mood::Running { frac: None } => parts.push("running".to_string()),
        Mood::Running { frac: Some(f) } => {
            parts.push("running".to_string());
            let pct = (f.clamp(0.0, 1.0) * 100.0).round() as i32;
            parts.push(format!("{} percent", pct));
        }
        Mood::Good => parts.push("done".to_string()),
        Mood::Bad => parts.push("failed".to_string()),
        Mood::Bell => parts.push("bell".to_string()),
    }
    if ssh {
        parts.push("ssh".to_string());
    }
    if log {
        parts.push("session log".to_string());
    }
    parts.join(", ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabKey {
    Select,
    Close,
    Rename,
    FocusLeft,
    FocusRight,
    MoveLeft,
    MoveRight,
    First,
    Last,
}

fn tab_key(name: &str, shift: bool) -> Option<TabKey> {
    match name {
        "Return" | "KP_Enter" | "space" => Some(TabKey::Select),
        "Delete" => Some(TabKey::Close),
        "F2" => Some(TabKey::Rename),
        "Left" => Some(if shift { TabKey::MoveLeft } else { TabKey::FocusLeft }),
        "Right" => Some(if shift { TabKey::MoveRight } else { TabKey::FocusRight }),
        "Home" => Some(TabKey::First),
        "End" => Some(TabKey::Last),
        _ => None,
    }
}

fn key_name(keyval: gdk::Key) -> &'static str {
    match keyval {
        gdk::Key::Return => "Return",
        gdk::Key::KP_Enter => "KP_Enter",
        gdk::Key::space => "space",
        gdk::Key::Delete => "Delete",
        gdk::Key::F2 => "F2",
        gdk::Key::Left => "Left",
        gdk::Key::Right => "Right",
        gdk::Key::Home => "Home",
        gdk::Key::End => "End",
        _ => "",
    }
}

struct TabEntry {
    id: usize,
    root: gtk4::Overlay,
    sign_revealer: gtk4::Revealer,
    sign: gtk4::DrawingArea,
    ssh_bar: gtk4::DrawingArea,
    label: gtk4::Label,
    stack: gtk4::Stack,
    entry: gtk4::Entry,
    log_sign: gtk4::Label,
    log_on: Cell<bool>,
    close: gtk4::Button,
    line_left: gtk4::DrawingArea,
    line_right: gtk4::DrawingArea,
    mood: Cell<Mood>,
    ssh_color: RefCell<Option<(f64, f64, f64)>>,
    auto_title: RefCell<String>,
    custom_name: RefCell<Option<String>>,
    active: Cell<bool>,
    hover: Cell<bool>,
    renaming: Cell<bool>,
    angle: Cell<f32>,
    good_alpha: Cell<f32>,
    good_timer: RefCell<Option<glib::SourceId>>,
    clear_timer: RefCell<Option<glib::SourceId>>,
    fade_timer: RefCell<Option<glib::SourceId>>,
    destroyed: Cell<bool>,
    words: RefCell<String>,
    chosen: Cell<bool>,
    place: Cell<(usize, usize)>,
}

impl TabEntry {
    fn effective_title(&self) -> String {
        if let Some(name) = self.custom_name.borrow().as_ref() {
            name.clone()
        } else {
            self.auto_title.borrow().clone()
        }
    }

    fn cancel_timers(&self) {
        if let Some(id) = self.good_timer.borrow_mut().take() {
            id.stop();
        }
        if let Some(id) = self.clear_timer.borrow_mut().take() {
            id.stop();
        }
        if let Some(id) = self.fade_timer.borrow_mut().take() {
            id.stop();
        }
    }
}

impl Drop for TabEntry {
    fn drop(&mut self) {
        self.destroyed.set(true);
        self.cancel_timers();
    }
}

pub struct TabStrip {
    root: gtk4::Box,
    scrolled: gtk4::ScrolledWindow,
    content: gtk4::Box,
    new_button: gtk4::Button,
    tabs: RefCell<Vec<Rc<TabEntry>>>,
    accent: RefCell<(f64, f64, f64)>,
    fg: RefCell<(f64, f64, f64)>,
    accent_hex: RefCell<String>,
    fg_hex: RefCell<String>,
    anim_timer: RefCell<Option<glib::SourceId>>,
    dragging: Cell<Option<usize>>,
    select_cb: RefCell<Option<Rc<dyn Fn(usize)>>>,
    close_cb: RefCell<Option<Rc<dyn Fn(usize)>>>,
    new_cb: RefCell<Option<Rc<dyn Fn()>>>,
    moved_cb: RefCell<Option<Rc<dyn Fn(&[usize])>>>,
    renamed_cb: RefCell<Option<Rc<dyn Fn(usize, Option<&str>)>>>,
    torn_cb: RefCell<Option<Rc<dyn Fn(usize)>>>,
    foreign_cb: RefCell<Option<Rc<dyn Fn(&str) -> bool>>>,
    left_at: Cell<Option<std::time::Instant>>,
    motion_added: Cell<bool>,
    destroyed: Cell<bool>,
    me: RefCell<Weak<TabStrip>>,
}

impl TabStrip {
    pub fn new() -> Rc<Self> {
        let root = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        root.add_css_class(STRIP_CLASS);
        root.set_valign(gtk4::Align::Center);

        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 2);
        content.set_valign(gtk4::Align::Center);
        a11y::part(&content, gtk4::AccessibleRole::TabList, "Tabs");

        let scrolled = gtk4::ScrolledWindow::new();
        scrolled.set_policy(gtk4::PolicyType::External, gtk4::PolicyType::Never);
        scrolled.set_child(Some(&content));
        scrolled.set_focusable(false);
        a11y::name(&scrolled, "Tabs");
        scrolled.set_valign(gtk4::Align::Center);
        scrolled.set_propagate_natural_width(true);
        scrolled.set_propagate_natural_height(true);
        // As wide as its tabs; the top bar gives it less when the window is small, and it scrolls.
        scrolled.set_max_content_width(8000);

        let new_button = gtk4::Button::new();
        new_button.add_css_class(NEW_CLASS);
        new_button.add_css_class("vaanam-key-focus");
        new_button.set_can_focus(true);
        new_button.set_focus_on_click(false);
        new_button.set_tooltip_text(Some("New tab"));
        new_button.set_label("+");
        new_button.set_valign(gtk4::Align::Center);
        a11y::name(&new_button, "New tab");

        root.append(&scrolled);
        root.append(&new_button);

        let rc = Rc::new_cyclic(|weak| TabStrip {
            root,
            scrolled,
            content,
            new_button,
            tabs: RefCell::new(Vec::new()),
            accent: RefCell::new((0.48, 0.64, 0.97)),
            fg: RefCell::new((0.9, 0.9, 0.9)),
            accent_hex: RefCell::new("#7aa2f7".to_string()),
            fg_hex: RefCell::new("#e6e6e6".to_string()),
            anim_timer: RefCell::new(None),
            dragging: Cell::new(None),
            select_cb: RefCell::new(None),
            close_cb: RefCell::new(None),
            new_cb: RefCell::new(None),
            moved_cb: RefCell::new(None),
            renamed_cb: RefCell::new(None),
            torn_cb: RefCell::new(None),
            foreign_cb: RefCell::new(None),
            left_at: Cell::new(None),
            motion_added: Cell::new(false),
            destroyed: Cell::new(false),
            me: RefCell::new(weak.clone()),
        });

        if let Some(display) = gdk::Display::default() {
            install_css(&display);
        }

        {
            let weak = Rc::downgrade(&rc);
            rc.new_button.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(ts) = weak.upgrade() {
                    if let Some(cb) = ts.new_cb.borrow().as_ref() {
                        cb();
                    }
                }
            });
});
        }

        {
            let weak = Rc::downgrade(&rc);
            let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
            scroll.connect_scroll(move |_, _dx, dy| crate::crash::guard("scroll", || {
                if let Some(ts) = weak.upgrade() {
                    let adj = ts.scrolled.hadjustment();
                    let step = 40.0;
                    adj.set_value((adj.value() + dy * step).min(adj.upper() - adj.page_size()).max(adj.lower()));
                }
                glib::Propagation::Stop
            }).unwrap_or(glib::Propagation::Proceed));
            rc.scrolled.add_controller(scroll);
        }

        {
            let weak = Rc::downgrade(&rc);
            rc.root.connect_map(move |_| {
 crate::crash::guard("map", || {
                if let Some(ts) = weak.upgrade() {
                    ts.update_anim_timer();
                }
            });
});
        }

        {
            let weak = Rc::downgrade(&rc);
            rc.scrolled.hadjustment().connect_page_size_notify(move |_| {
                crate::crash::guard("page_size", || {
                    if let Some(ts) = weak.upgrade() {
                        let tabs: Vec<Rc<TabEntry>> = ts.tabs.borrow().clone();
                        if let Some(t) = tabs.iter().find(|t| t.active.get()).cloned() {
                            let ts_c = Rc::downgrade(&ts);
                            let t_c = Rc::downgrade(&t);
                            crate::timers::idle_add_local_once(move || {
                                crate::crash::guard("scroll_now", || {
                                    if let (Some(ts), Some(t)) = (ts_c.upgrade(), t_c.upgrade()) {
                                        ts.scroll_now(&t);
                                    }
                                });
                            });
                        }
                    }
                });
            });
        }

        // Foreign tabs dropped beside the tabs of this strip.
        {
            let weak = Rc::downgrade(&rc);
            let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
            drop.connect_drop(move |_, value, _x, _y| crate::crash::guard("drop", || {
                let text = value.get::<String>().unwrap_or_default();
                let (_, pid) = match crate::handoff::parse_drag(&text) {
                    Some(v) => v,
                    None => return false,
                };
                let own = pid == 0 || pid == std::process::id() as i32;
                if own {
                    return false;
                }
                if let Some(ts) = weak.upgrade() {
                    let cb = ts.foreign_cb.borrow().clone();
                    if let Some(cb) = cb {
                        return cb(&text);
                    }
                }
                false
            }).unwrap_or(false));
            rc.root.add_controller(drop);
        }
        {
            let weak = Rc::downgrade(&rc);
            rc.root.connect_unmap(move |_| {
 crate::crash::guard("unmap", || {
                if let Some(ts) = weak.upgrade() {
                    ts.stop_anim_timer();
                }
            });
});
        }

        rc
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn room(&self) -> gtk4::Adjustment {
        self.scrolled.hadjustment()
    }

    pub fn connect_select<F: Fn(usize) + 'static>(&self, f: F) {
        *self.select_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_close<F: Fn(usize) + 'static>(&self, f: F) {
        *self.close_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_new<F: Fn() + 'static>(&self, f: F) {
        *self.new_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_moved<F: Fn(&[usize]) + 'static>(&self, f: F) {
        *self.moved_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_renamed<F: Fn(usize, Option<&str>) + 'static>(&self, f: F) {
        *self.renamed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_torn<F: Fn(usize) + 'static>(&self, f: F) {
        *self.torn_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_foreign<F: Fn(&str) -> bool + 'static>(&self, f: F) {
        *self.foreign_cb.borrow_mut() = Some(Rc::new(f));
    }

    fn find(&self, id: usize) -> Option<Rc<TabEntry>> {
        self.tabs.borrow().iter().find(|t| t.id == id).cloned()
    }

    pub fn add(&self, id: usize, title: &str) {
        if self.destroyed.get() || self.find(id).is_some() {
            return;
        }
        let root = gtk4::Overlay::new();
        root.add_css_class(TAB_CLASS);
        root.add_css_class("vaanam-key-focus");
        root.set_valign(gtk4::Align::Center);
        root.set_tooltip_text(None);
        root.set_focusable(true);
        root.set_focus_on_click(false);
        a11y::role(&root, gtk4::AccessibleRole::Tab);

        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        content.set_valign(gtk4::Align::Center);

        let ssh_bar = gtk4::DrawingArea::new();
        ssh_bar.set_size_request(2, 12);
        ssh_bar.set_valign(gtk4::Align::Center);
        ssh_bar.set_can_focus(false);
        ssh_bar.set_visible(false);
        a11y::silent(&ssh_bar);
        ssh_bar.set_draw_func(|_, cr, w, h| {
 crate::crash::guard("draw_func", || {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.0);
            let _ = (w, h);
        });
});

        let sign = gtk4::DrawingArea::new();
        sign.set_size_request(SIGN_SIZE, SIGN_SIZE);
        sign.set_valign(gtk4::Align::Center);
        sign.set_can_focus(false);
        sign.set_visible(true);
        a11y::silent(&sign);

        let sign_revealer = gtk4::Revealer::new();
        sign_revealer.set_transition_type(gtk4::RevealerTransitionType::SlideRight);
        sign_revealer.set_transition_duration(120);
        sign_revealer.set_reveal_child(false);
        sign_revealer.set_can_focus(false);
        sign_revealer.set_child(Some(&sign));

        let label = gtk4::Label::new(Some(title));
        label.set_ellipsize(pango::EllipsizeMode::Middle);
        label.set_max_width_chars(22);
        label.set_can_focus(false);
        label.set_valign(gtk4::Align::Center);
        label.set_hexpand(false);

        let entry = gtk4::Entry::new();
        entry.add_css_class(RENAME_CLASS);
        entry.set_can_focus(true);
        entry.set_visible(false);
        entry.set_valign(gtk4::Align::Center);
        entry.set_width_chars(10);
        a11y::name(&entry, "Name of the tab");

        let stack = gtk4::Stack::new();
        stack.set_hhomogeneous(false);
        stack.set_valign(gtk4::Align::Center);
        stack.add_child(&label);
        stack.add_child(&entry);
        stack.set_visible_child(&label);

        let log_sign = gtk4::Label::new(Some("LOG"));
        log_sign.add_css_class(LOG_CLASS);
        log_sign.set_can_focus(false);
        log_sign.set_valign(gtk4::Align::Center);
        log_sign.set_tooltip_text(Some("The text of this tab goes into a log file"));
        log_sign.set_visible(false);

        let close = gtk4::Button::new();
        close.add_css_class(CLOSE_CLASS);
        close.set_can_focus(false);
        close.set_valign(gtk4::Align::Center);
        close.set_label("\u{2715}");
        close.set_opacity(0.0);
        close.set_tooltip_text(Some("Close tab"));
        a11y::name(&close, &format!("Close tab {}", title));
        a11y::way(&close, "Delete on the tab");

        content.append(&ssh_bar);
        content.append(&sign_revealer);
        content.append(&stack);
        content.append(&log_sign);
        content.append(&close);

        let line_left = gtk4::DrawingArea::new();
        line_left.set_size_request(2, -1);
        line_left.set_halign(gtk4::Align::Start);
        line_left.set_valign(gtk4::Align::Fill);
        line_left.set_can_focus(false);
        line_left.set_visible(false);
        a11y::silent(&line_left);

        let line_right = gtk4::DrawingArea::new();
        line_right.set_size_request(2, -1);
        line_right.set_halign(gtk4::Align::End);
        line_right.set_valign(gtk4::Align::Fill);
        line_right.set_can_focus(false);
        line_right.set_visible(false);
        a11y::silent(&line_right);

        // The content is the main child: an overlay child would give the tab no width.
        root.set_child(Some(&content));
        root.add_overlay(&line_left);
        root.add_overlay(&line_right);

        let tab = Rc::new(TabEntry {
            id,
            root: root.clone(),
            sign_revealer,
            sign: sign.clone(),
            ssh_bar: ssh_bar.clone(),
            label: label.clone(),
            stack,
            entry: entry.clone(),
            log_sign: log_sign.clone(),
            log_on: Cell::new(false),
            close: close.clone(),
            line_left: line_left.clone(),
            line_right: line_right.clone(),
            mood: Cell::new(Mood::Idle),
            ssh_color: RefCell::new(None),
            auto_title: RefCell::new(title.to_string()),
            custom_name: RefCell::new(None),
            active: Cell::new(false),
            hover: Cell::new(false),
            renaming: Cell::new(false),
            angle: Cell::new(0.0),
            good_alpha: Cell::new(1.0),
            good_timer: RefCell::new(None),
            clear_timer: RefCell::new(None),
            fade_timer: RefCell::new(None),
            destroyed: Cell::new(false),
            words: RefCell::new(String::new()),
            chosen: Cell::new(false),
            place: Cell::new((0, 0)),
        });

        // Sign drawing.
        {
            let weak = Rc::downgrade(&tab);
            let weak_ts = self.me.borrow().clone();
            sign.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if let Some(t) = weak.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        draw_sign(&t, &ts, cr, w, h);
                    }
                }
            });
});
        }

        // SSH bar drawing.
        {
            let weak = Rc::downgrade(&tab);
            ssh_bar.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if let Some(t) = weak.upgrade() {
                    if let Some((r, g, b)) = *t.ssh_color.borrow() {
                        cr.set_source_rgba(r, g, b, 0.9);
                        let radius = (w as f64).min(h as f64) / 2.0;
                        cr.arc(radius, h as f64 / 2.0, radius, 0.0, std::f64::consts::PI * 2.0);
                        fill(cr);
                    }
                }
            });
});
        }

        // Drag lines drawing.
        {
            let weak_ts = self.me.borrow().clone();
            line_left.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if let Some(ts) = weak_ts.upgrade() {
                    let (r, g, b) = *ts.accent.borrow();
                    cr.set_source_rgba(r, g, b, 0.95);
                    cr.rectangle(0.0, 0.0, w as f64, h as f64);
                    fill(cr);
                }
            });
});
        }
        {
            let weak_ts = self.me.borrow().clone();
            line_right.set_draw_func(move |_, cr, w, h| {
 crate::crash::guard("draw_func", || {
                if let Some(ts) = weak_ts.upgrade() {
                    let (r, g, b) = *ts.accent.borrow();
                    cr.set_source_rgba(r, g, b, 0.95);
                    cr.rectangle(0.0, 0.0, w as f64, h as f64);
                    fill(cr);
                }
            });
});
        }

        // Hover.
        {
            let weak = Rc::downgrade(&tab);
            let motion = gtk4::EventControllerMotion::new();
            motion.connect_enter(move |_, _, _| {
 crate::crash::guard("enter", || {
                if let Some(t) = weak.upgrade() {
                    t.hover.set(true);
                    update_tab_visuals(&t);
                }
            });
});
            let weak = Rc::downgrade(&tab);
            motion.connect_leave(move |_| {
 crate::crash::guard("leave", || {
                if let Some(t) = weak.upgrade() {
                    t.hover.set(false);
                    update_tab_visuals(&t);
                }
            });
});
            root.add_controller(motion);
        }

        // Drag source.
        let drag = gtk4::DragSource::new();
        drag.set_actions(gdk::DragAction::MOVE);
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            drag.connect_prepare(move |_, _x, _y| {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        ts.dragging.set(Some(t.id));
                        let text = crate::handoff::drag_text(t.id);
                        let value = glib::Value::from(&text);
                        return Some(gdk::ContentProvider::for_value(&value));
                    }
                }
                None
            });
            let weak_ts = self.me.borrow().clone();
            let weak_icon = Rc::downgrade(&tab);
            drag.connect_drag_begin(move |src, _| {
 crate::crash::guard("drag_begin", || {
                if let Some(t) = weak_icon.upgrade() {
                    let picture = gtk4::WidgetPaintable::new(Some(&t.root)).current_image();
                    src.set_icon(Some(&picture), t.root.width() / 2, t.root.height() / 2);
                    if let Some(ts) = weak_ts.upgrade() {
                        ts.left_at.set(None);
                        if !ts.motion_added.get() {
                            ts.motion_added.set(true);
                            if let Some(root) = t.root.root() {
                                let motion = gtk4::DropControllerMotion::new();
                                let ts_w = ts.me.borrow().clone();
                                motion.connect_enter(move |_, _x, _y| {
                                    crate::crash::guard("enter", || {
                                        if let Some(ts) = ts_w.upgrade() {
                                            ts.left_at.set(None);
                                        }
                                    });
                                });
                                let ts_w = ts.me.borrow().clone();
                                motion.connect_leave(move |_| {
                                    crate::crash::guard("leave", || {
                                        if let Some(ts) = ts_w.upgrade() {
                                            ts.left_at.set(Some(std::time::Instant::now()));
                                        }
                                    });
                                });
                                root.add_controller(motion);
                            }
                        }
                    }
                }
            });
});
            let weak_ts_end = self.me.borrow().clone();
            drag.connect_drag_end(move |_, _drag, _delete| {
 crate::crash::guard("drag_end", || {
                if let Some(ts) = weak_ts_end.upgrade() {
                    ts.dragging.set(None);
                    ts.hide_drop_lines();
                }
            });
});
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            drag.connect_drag_cancel(move |_, _drag, reason| crate::crash::guard("drag_cancel", || {
                if reason == gdk::DragCancelReason::UserCancelled {
                    return false;
                }
                let Some(t) = weak_tab.upgrade() else { return false };
                let Some(ts) = weak_ts.upgrade() else { return false };
                // On Wayland the button goes up before the leave event: only a pointer that
                // really left the window more than 150 ms ago tears the tab off.
                let left_ms_ago = ts
                    .left_at
                    .get()
                    .map(|at| at.elapsed().as_millis());
                if !dropped_outside(left_ms_ago) {
                    return false;
                }
                let id = t.id;
                let ts_c = weak_ts.clone();
                crate::timers::idle_add_local_once(move || {
                    if let Some(ts) = ts_c.upgrade() {
                        let cb = ts.torn_cb.borrow().clone();
                        if let Some(cb) = cb {
                            cb(id);
                        }
                    }
                });
                true
            }).unwrap_or(false));
        }

        // Click select.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let click = gtk4::GestureClick::new();
            click.set_button(1);
            click.connect_pressed(|g, _, _, _| {
                crate::crash::guard("pressed", || {
                    g.set_state(gtk4::EventSequenceState::Claimed);
                });
            });
            click.connect_released(move |_, _n, _x, _y| {
 crate::crash::guard("released", || {
                if let Some(t) = weak_tab.upgrade() {
                    // The second click of a rename: the entry keeps the focus.
                    if t.renaming.get() {
                        return;
                    }
                    if let Some(ts) = weak_ts.upgrade() {
                        if let Some(cb) = ts.select_cb.borrow().as_ref() {
                            cb(t.id);
                        }
                    }
                }
            });
});
            click.group_with(&drag);
            root.add_controller(click);
        }

        // Double click rename.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let click = gtk4::GestureClick::new();
            click.set_button(1);
            click.connect_pressed(move |g, n, _x, _y| {
 crate::crash::guard("pressed", || {
                if n == 2 {
                    // Ours: the title bar under the tabs would maximise the window.
                    g.set_state(gtk4::EventSequenceState::Claimed);
                    if let Some(t) = weak_tab.upgrade() {
                        if let Some(ts) = weak_ts.upgrade() {
                            ts.rename(t.id);
                        }
                    }
                }
            });
});
            click.group_with(&drag);
            root.add_controller(click);
        }

        // Close button.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            close.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        if let Some(cb) = ts.close_cb.borrow().as_ref() {
                            cb(t.id);
                        }
                    }
                }
            });
});
        }

        // Middle click close.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let click = gtk4::GestureClick::new();
            click.set_button(2);
            click.connect_pressed(move |g, _n, _x, _y| {
 crate::crash::guard("pressed", || {
                g.set_state(gtk4::EventSequenceState::Claimed);
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        if let Some(cb) = ts.close_cb.borrow().as_ref() {
                            cb(t.id);
                        }
                    }
                }
            });
});
            root.add_controller(click);
        }

        // Keys on a focused tab.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let key = gtk4::EventControllerKey::new();
            key.set_propagation_phase(gtk4::PropagationPhase::Bubble);
            key.connect_key_pressed(move |_, keyval, _keycode, state| crate::crash::guard("key_pressed", || {
                let Some(t) = weak_tab.upgrade() else { return glib::Propagation::Proceed };
                if !t.root.is_focus() {
                    return glib::Propagation::Proceed;
                }
                let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                let Some(k) = tab_key(key_name(keyval), shift) else {
                    return glib::Propagation::Proceed;
                };
                let Some(ts) = weak_ts.upgrade() else { return glib::Propagation::Proceed };
                match k {
                    TabKey::Select => {
                        let cb = ts.select_cb.borrow().clone();
                        if let Some(cb) = cb {
                            cb(t.id);
                        }
                    }
                    TabKey::Close => {
                        let cb = ts.close_cb.borrow().clone();
                        if let Some(cb) = cb {
                            cb(t.id);
                        }
                    }
                    TabKey::Rename => ts.rename(t.id),
                    TabKey::FocusLeft => ts.focus_neighbour(t.id, -1),
                    TabKey::FocusRight => ts.focus_neighbour(t.id, 1),
                    TabKey::MoveLeft => {
                        ts.shift(t.id, -1);
                    }
                    TabKey::MoveRight => {
                        ts.shift(t.id, 1);
                    }
                    TabKey::First => ts.focus_edge(true),
                    TabKey::Last => ts.focus_edge(false),
                }
                glib::Propagation::Stop
            }).unwrap_or(glib::Propagation::Proceed));
            root.add_controller(key);
        }

        // Rename entry.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            entry.connect_activate(move |_| {
 crate::crash::guard("activate", || {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        ts.commit_rename(&t);
                    }
                }
            });
});
        }
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let focus = gtk4::EventControllerFocus::new();
            focus.connect_leave(move |_| {
 crate::crash::guard("leave", || {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        if t.renaming.get() {
                            ts.commit_rename(&t);
                        }
                    }
                }
            });
});
            entry.add_controller(focus);
        }
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let key = gtk4::EventControllerKey::new();
            key.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key.connect_key_pressed(move |_, keyval, _keycode, _state| crate::crash::guard("key_pressed", || {
                if keyval == gdk::Key::Escape {
                    if let Some(t) = weak_tab.upgrade() {
                        if let Some(ts) = weak_ts.upgrade() {
                            ts.cancel_rename(&t);
                        }
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            entry.add_controller(key);
        }

        root.add_controller(drag);

        // Drop target.
        {
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            let drop = gtk4::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
            drop.connect_motion(move |_, x, _y| crate::crash::guard("motion", || {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        if let Some(dragged) = ts.dragging.get() {
                            if dragged != t.id {
                                let w = t.root.width() as f64;
                                let before = drop_place(x, w);
                                ts.show_drop_line(&t, before);
                                return gdk::DragAction::MOVE;
                            }
                        } else {
                            return gdk::DragAction::MOVE;
                        }
                    }
                }
                gdk::DragAction::empty()
            }).unwrap_or(gdk::DragAction::empty()));
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            drop.connect_leave(move |_| {
 crate::crash::guard("leave", || {
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        ts.hide_drop_line(&t);
                    }
                }
            });
});
            let weak_ts = self.me.borrow().clone();
            let weak_tab = Rc::downgrade(&tab);
            drop.connect_drop(move |_, value, x, _y| crate::crash::guard("drop", || {
                let text = value.get::<String>().unwrap_or_default();
                let (dragged, pid) = match crate::handoff::parse_drag(&text) {
                    Some(v) => v,
                    None => return false,
                };
                let own = pid == 0 || pid == std::process::id() as i32;
                if !own {
                    if let Some(ts) = weak_ts.upgrade() {
                        let cb = ts.foreign_cb.borrow().clone();
                        if let Some(cb) = cb {
                            return cb(&text);
                        }
                    }
                    return false;
                }
                if let Some(t) = weak_tab.upgrade() {
                    if let Some(ts) = weak_ts.upgrade() {
                        if dragged == t.id {
                            ts.hide_drop_line(&t);
                            return false;
                        }
                        let w = t.root.width() as f64;
                        let before = drop_place(x, w);
                        ts.move_tab(dragged, t.id, before);
                        ts.hide_drop_line(&t);
                        return true;
                    }
                }
                false
            }).unwrap_or(false));
            root.add_controller(drop);
        }

        self.content.append(&root);
        self.tabs.borrow_mut().push(tab);
        self.refresh_titles();
        self.tell();
        self.update_anim_timer();
    }

    pub fn remove(&self, id: usize) {
        let tab = match self.find(id) {
            Some(t) => t,
            None => return,
        };
        let had_focus = tab.root.is_focus();
        let idx = self.tabs.borrow().iter().position(|t| t.id == id);
        tab.cancel_timers();
        tab.destroyed.set(true);
        self.content.remove(&tab.root);
        self.tabs.borrow_mut().retain(|t| t.id != id);
        self.refresh_titles();
        self.tell();
        if had_focus {
            let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
            let next = idx
                .and_then(|i| tabs.get(i).cloned())
                .or_else(|| tabs.last().cloned());
            if let Some(t) = next {
                t.root.grab_focus();
            }
        }
        self.update_anim_timer();
    }

    pub fn set_active(&self, id: usize) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        for t in &tabs {
            let active = t.id == id;
            if t.active.get() != active {
                t.active.set(active);
                update_tab_visuals(t);
            }
        }
        self.tell();
        if let Some(t) = self.find(id) {
            if t.mood.get().is_good() || t.mood.get().is_bad() || t.mood.get().is_bell() {
                if let Some(old) = t.clear_timer.borrow_mut().take() {
                    old.stop();
                }
                let weak = Rc::downgrade(&t);
                let weak_ts = self.me.borrow().clone();
                let sid = crate::timers::timeout_add_local_once(Duration::from_millis(1200), move || {
                    if let Some(t) = weak.upgrade() {
                        t.clear_timer.borrow_mut().take();
                        if let Some(ts) = weak_ts.upgrade() {
                            if t.active.get() {
                                ts.set_mood(t.id, Mood::Idle);
                            }
                        }
                    }
                });
                *t.clear_timer.borrow_mut() = Some(sid);
            }
            self.scroll_into_view(&t);
        }
    }

    pub fn set_title(&self, id: usize, title: &str) {
        if let Some(t) = self.find(id) {
            if t.custom_name.borrow().is_some() {
                return;
            }
            *t.auto_title.borrow_mut() = title.to_string();
            self.refresh_titles();
        }
    }

    pub fn set_name(&self, id: usize, name: Option<&str>) {
        if let Some(t) = self.find(id) {
            *t.custom_name.borrow_mut() = name.map(|s| s.to_string());
            self.refresh_titles();
        }
    }

    #[cfg(test)]
    pub fn name(&self, id: usize) -> Option<String> {
        self.find(id).and_then(|t| t.custom_name.borrow().clone())
    }

    #[cfg(test)]
    pub fn title(&self, id: usize) -> String {
        self.find(id).map(|t| t.effective_title()).unwrap_or_default()
    }

    /// Build a strip, add one tab, use every call once and return the state line.
    #[cfg(test)]
    pub fn smoke() -> String {
        let ts = TabStrip::new();
        ts.add(1, "one");
        ts.set_active(1);
        ts.set_title(1, "one");
        ts.set_name(1, Some("named"));
        let _ = ts.name(1);
        let _ = ts.title(1);
        ts.set_mood(1, Mood::Running { frac: Some(0.5) });
        ts.set_mood(1, Mood::Good);
        ts.set_mood(1, Mood::Bad);
        ts.set_mood(1, Mood::Bell);
        ts.set_mood(1, Mood::Idle);
        ts.set_ssh(1, Some("#7aa2f7"));
        ts.set_log(1, true);
        ts.set_accent("#7aa2f7", "#e6e6e6");
        let _ = ts.order();
        ts.rename(1);
        ts.remove(1);
        ts.state_line()
    }

    pub fn set_mood(&self, id: usize, mood: Mood) {
        let t = match self.find(id) {
            Some(t) => t,
            None => return,
        };
        if let Some(old) = t.clear_timer.borrow_mut().take() {
            old.stop();
        }
        if let Some(old) = t.good_timer.borrow_mut().take() {
            old.stop();
        }
        if let Some(old) = t.fade_timer.borrow_mut().take() {
            old.stop();
        }
        t.mood.set(mood);
        t.good_alpha.set(1.0);
        t.sign_revealer.set_reveal_child(!mood.is_idle());
        if mood.is_good() && t.active.get() {
            let weak = Rc::downgrade(&t);
            let weak_ts = self.me.borrow().clone();
            let sid = crate::timers::timeout_add_local_once(Duration::from_secs(4), move || {
                if let Some(t) = weak.upgrade() {
                    t.good_timer.borrow_mut().take();
                    if let Some(ts) = weak_ts.upgrade() {
                        if t.mood.get().is_good() && t.active.get() {
                            ts.start_good_fade(&t);
                        }
                    }
                }
            });
            *t.good_timer.borrow_mut() = Some(sid);
        }
        t.sign.queue_draw();
        self.tell();
        self.update_anim_timer();
    }

    pub fn set_log(&self, id: usize, on: bool) {
        if let Some(t) = self.find(id) {
            t.log_on.set(on);
            t.log_sign.set_visible(on);
            self.tell();
        }
    }

    pub fn set_ssh(&self, id: usize, color: Option<&str>) {
        if let Some(t) = self.find(id) {
            let rgb = color.and_then(hex_rgb);
            *t.ssh_color.borrow_mut() = rgb;
            t.ssh_bar.set_visible(rgb.is_some());
            t.ssh_bar.queue_draw();
            self.tell();
        }
    }

    pub fn set_accent(&self, accent: &str, fg: &str) {
        if let Some(rgb) = hex_rgb(accent) {
            *self.accent.borrow_mut() = rgb;
        }
        if let Some(rgb) = hex_rgb(fg) {
            *self.fg.borrow_mut() = rgb;
        }
        *self.accent_hex.borrow_mut() = accent.to_string();
        *self.fg_hex.borrow_mut() = fg.to_string();
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        for t in &tabs {
            update_tab_visuals(t);
            t.sign.queue_draw();
            t.line_left.queue_draw();
            t.line_right.queue_draw();
        }
    }

    pub fn order(&self) -> Vec<usize> {
        self.tabs.borrow().iter().map(|t| t.id).collect()
    }

    pub fn rename(&self, id: usize) {
        let t = match self.find(id) {
            Some(t) => t,
            None => return,
        };
        if t.renaming.get() {
            return;
        }
        t.renaming.set(true);
        let title = t.effective_title();
        t.entry.set_text(&title);
        // A stack does not turn to a hidden child: show it first.
        t.entry.set_visible(true);
        t.stack.set_visible_child(&t.entry);
        t.entry.grab_focus();
        t.entry.select_region(0, -1);
    }

    fn commit_rename(&self, t: &Rc<TabEntry>) {
        if !t.renaming.get() {
            return;
        }
        t.renaming.set(false);
        let text = t.entry.text().to_string();
        let name = if text.trim().is_empty() {
            None
        } else {
            Some(text.trim().to_string())
        };
        *t.custom_name.borrow_mut() = name.clone();
        t.stack.set_visible_child(&t.label);
        t.entry.set_visible(false);
        self.refresh_titles();
        self.tell();
        let cb = self.renamed_cb.borrow().clone();
        if let Some(cb) = cb {
            cb(t.id, name.as_deref());
        }
    }

    fn cancel_rename(&self, t: &Rc<TabEntry>) {
        if !t.renaming.get() {
            return;
        }
        t.renaming.set(false);
        t.stack.set_visible_child(&t.label);
        t.entry.set_visible(false);
    }

    fn refresh_titles(&self) {
        let n = self.tabs.borrow().len();
        let max = max_chars_for(n);
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        for t in &tabs {
            let full = t.effective_title();
            let shown = ellipsize_middle(&full, max);
            t.label.set_text(&shown);
            t.label.set_max_width_chars(max as i32 + 1);
            // The title is already short: without a minimum the strip gives it three dots.
            t.label.set_width_chars(
                (shown.chars().count() as i32 + 1).clamp(3, max as i32 + 1),
            );
            if shown != full {
                t.root.set_tooltip_text(Some(&full));
            } else {
                t.root.set_tooltip_text(None);
            }
        }
        self.tell();
    }

    /// Tell screen readers the words, the chosen state and the place of every tab.
    /// Only what changed is set again.
    fn tell(&self) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        let n = tabs.len();
        for (idx, t) in tabs.iter().enumerate() {
            let title = t.effective_title();
            let words = tab_words(
                &title,
                t.mood.get(),
                t.ssh_color.borrow().is_some(),
                t.log_on.get(),
            );
            if *t.words.borrow() != words {
                a11y::name(&t.root, &words);
                a11y::name(&t.close, &format!("Close tab {}", title));
                *t.words.borrow_mut() = words;
            }
            let active = t.active.get();
            if t.chosen.get() != active {
                a11y::chosen(&t.root, active);
                t.chosen.set(active);
            }
            let place = (idx + 1, n);
            if t.place.get() != place {
                a11y::place(&t.root, place.0, place.1);
                t.place.set(place);
            }
        }
    }

    fn focus_neighbour(&self, id: usize, dir: i32) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        let Some(idx) = tabs.iter().position(|t| t.id == id) else { return };
        let next = idx as i32 + dir;
        if next < 0 {
            return;
        }
        if let Some(t) = tabs.get(next as usize) {
            t.root.grab_focus();
        } else if dir > 0 {
            self.new_button.grab_focus();
        }
    }

    fn focus_edge(&self, first: bool) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        if let Some(t) = if first { tabs.first() } else { tabs.last() } {
            t.root.grab_focus();
        }
    }

    pub fn focus_tab(&self, id: usize) {
        if let Some(t) = self.find(id) {
            t.root.grab_focus();
        }
    }

    pub fn shift(&self, id: usize, by: i32) -> bool {
        let order = self.order();
        let Some(idx) = order.iter().position(|x| *x == id) else { return false };
        let target = idx as i32 + by;
        if target < 0 || target as usize >= order.len() {
            return false;
        }
        let mut new_order = order;
        new_order.swap(idx, target as usize);
        self.set_order(new_order);
        true
    }

    /// Scroll to a tab. A new tab has no place yet, so look again after the next layout.
    fn scroll_into_view(&self, t: &Rc<TabEntry>) {
        self.scroll_now(t);
        let (me, tab) = (self.me.borrow().clone(), Rc::downgrade(t));
        crate::timers::timeout_add_local_once(Duration::from_millis(80), move || {
            if let (Some(ts), Some(t)) = (me.upgrade(), tab.upgrade()) {
                if t.active.get() {
                    ts.scroll_now(&t);
                }
            }
        });
    }

    fn scroll_now(&self, t: &Rc<TabEntry>) {
        let adj = self.scrolled.hadjustment();
        if let Some(rect) = t.root.compute_bounds(&self.content) {
            let x = rect.x() as f64;
            let w = rect.width() as f64;
            let page = adj.page_size();
            let val = adj.value();
            if x < val {
                adj.set_value(x);
            } else if x + w > val + page {
                adj.set_value((x + w - page).max(adj.lower()));
            }
        }
    }

    fn show_drop_line(&self, t: &Rc<TabEntry>, before: bool) {
        t.line_left.set_visible(before);
        t.line_right.set_visible(!before);
        t.line_left.queue_draw();
        t.line_right.queue_draw();
    }

    fn hide_drop_line(&self, t: &Rc<TabEntry>) {
        t.line_left.set_visible(false);
        t.line_right.set_visible(false);
    }

    fn hide_drop_lines(&self) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        for t in &tabs {
            t.line_left.set_visible(false);
            t.line_right.set_visible(false);
        }
    }

    fn set_order(&self, new_order: Vec<usize>) {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        let mut ordered: Vec<Rc<TabEntry>> = Vec::with_capacity(new_order.len());
        for id in &new_order {
            if let Some(t) = tabs.iter().find(|t| t.id == *id) {
                ordered.push(t.clone());
            }
        }
        let focused = ordered.iter().find(|t| t.root.is_focus()).cloned();
        if focused.is_some() {
            if let Some(root) = self.root.root() {
                root.set_focus(None::<&gtk4::Widget>);
            }
        }
        for t in &ordered {
            self.content.remove(&t.root);
        }
        for t in &ordered {
            self.content.append(&t.root);
        }
        *self.tabs.borrow_mut() = ordered;
        if let Some(t) = focused {
            t.root.grab_focus();
        }
        let cb = self.moved_cb.borrow().clone();
        if let Some(cb) = cb {
            cb(&new_order);
        }
        self.refresh_titles();
        self.tell();
    }

    fn move_tab(&self, dragged: usize, target: usize, before: bool) {
        let order = self.order();
        let new_order = order_after_move(&order, dragged, target, before);
        if new_order == order {
            return;
        }
        self.set_order(new_order);
    }

    pub fn place(&self, id: usize, index: usize) {
        let order = self.order();
        let new_order = order_with(&order, id, index);
        if new_order == order {
            return;
        }
        self.set_order(new_order);
    }

    fn start_good_fade(&self, t: &Rc<TabEntry>) {
        if let Some(old) = t.fade_timer.borrow_mut().take() {
            old.stop();
        }
        let weak = Rc::downgrade(t);
        let weak_ts = self.me.borrow().clone();
        let sid = crate::timers::timeout_add_local(Duration::from_millis(50), move || {
            if let Some(t) = weak.upgrade() {
                if let Some(ts) = weak_ts.upgrade() {
                    if !t.mood.get().is_good() || !t.active.get() {
                        if let Some(id) = t.fade_timer.borrow_mut().take() {
                            id.stop();
                        }
                        return glib::ControlFlow::Break;
                    }
                    let a = (t.good_alpha.get() - 0.12).max(0.0);
                    t.good_alpha.set(a);
                    t.sign.queue_draw();
                    if a <= 0.0 {
                        ts.set_mood(t.id, Mood::Idle);
                        if let Some(id) = t.fade_timer.borrow_mut().take() {
                            id.stop();
                        }
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            } else {
                glib::ControlFlow::Break
            }
        });
        *t.fade_timer.borrow_mut() = Some(sid);
    }

    fn update_anim_timer(&self) {
        if self.destroyed.get() {
            return;
        }
        let need = !crate::calm::still()
            && self.tabs.borrow().iter().any(|t| t.mood.get().is_running_unknown());
        if need && self.root.is_mapped() {
            if self.anim_timer.borrow().is_none() {
                let weak = self.me.borrow().clone();
                let sid = crate::timers::timeout_add_local(Duration::from_millis(83), move || {
                    if let Some(ts) = weak.upgrade() {
                        if ts.destroyed.get() || !ts.root.is_mapped() {
                            ts.stop_anim_timer();
                            return glib::ControlFlow::Break;
                        }
                        let tabs: Vec<Rc<TabEntry>> = ts.tabs.borrow().clone();
                        let mut any = false;
                        for t in &tabs {
                            if t.mood.get().is_running_unknown() {
                                any = true;
                                let a = (t.angle.get() + 0.12) % (std::f32::consts::PI * 2.0);
                                t.angle.set(a);
                                t.sign.queue_draw();
                            }
                        }
                        if !any {
                            ts.stop_anim_timer();
                            return glib::ControlFlow::Break;
                        }
                        glib::ControlFlow::Continue
                    } else {
                        glib::ControlFlow::Break
                    }
                });
                *self.anim_timer.borrow_mut() = Some(sid);
            }
        } else {
            self.stop_anim_timer();
        }
    }

    fn stop_anim_timer(&self) {
        if let Some(id) = self.anim_timer.borrow_mut().take() {
            id.stop();
        }
    }

    pub fn state_line(&self) -> String {
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        let active = tabs.iter().find(|t| t.active.get()).map(|t| t.id);
        let mut parts = Vec::new();
        for t in &tabs {
            let title = t.effective_title();
            let mood = mood_text(t.mood.get());
            let log = if t.log_on.get() { " log" } else { "" };
            parts.push(format!("{}:\"{}\" {}{}", t.id, title, mood, log));
        }
        let active_s = active.map(|a| a.to_string()).unwrap_or_else(|| "none".to_string());
        format!("TABS n={} active={} | {}", tabs.len(), active_s, parts.join(" | "))
    }
}

impl Drop for TabStrip {
    fn drop(&mut self) {
        self.destroyed.set(true);
        self.stop_anim_timer();
        let tabs: Vec<Rc<TabEntry>> = self.tabs.borrow().clone();
        for t in &tabs {
            t.cancel_timers();
        }
    }
}

fn update_tab_visuals(t: &Rc<TabEntry>) {
    if t.active.get() {
        t.root.add_css_class(TAB_ACTIVE_CLASS);
    } else {
        t.root.remove_css_class(TAB_ACTIVE_CLASS);
    }
    if t.hover.get() {
        t.root.add_css_class(TAB_HOVER_CLASS);
    } else {
        t.root.remove_css_class(TAB_HOVER_CLASS);
    }
    let opacity = if t.hover.get() {
        1.0
    } else if t.active.get() {
        0.45
    } else {
        0.0
    };
    t.close.set_opacity(opacity);
    t.close.set_visible(true);

    let attrs = pango::AttrList::new();
    let weight = if t.active.get() {
        pango::Weight::Semibold
    } else {
        pango::Weight::Normal
    };
    attrs.insert(pango::AttrInt::new_weight(weight));
    t.label.set_attributes(Some(&attrs));
    t.label.set_opacity(if t.active.get() { 1.0 } else { 0.62 });
}

fn draw_sign(t: &Rc<TabEntry>, ts: &Rc<TabStrip>, cr: &cairo::Context, w: i32, h: i32) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    let r = (w.min(h) as f64) / 2.0 - 1.0;
    let (ar, ag, ab) = *ts.accent.borrow();
    match t.mood.get() {
        Mood::Idle => {}
        Mood::Running { frac: Some(f) } => {
            let f = f.clamp(0.0, 1.0) as f64;
            cr.set_source_rgba(ar, ag, ab, 0.18);
            cr.set_line_width(1.5);
            cr.arc(cx, cy, r, 0.0, std::f64::consts::PI * 2.0);
            stroke(cr);
            cr.set_source_rgba(ar, ag, ab, 0.95);
            cr.arc(cx, cy, r, -std::f64::consts::FRAC_PI_2, -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * 2.0 * f);
            stroke(cr);
        }
        Mood::Running { frac: None } => {
            cr.set_source_rgba(ar, ag, ab, 0.95);
            cr.set_line_width(1.5);
            if crate::calm::still() {
                // No motion: a fixed three-quarter ring instead of a turning arc.
                cr.arc(cx, cy, r, -std::f64::consts::FRAC_PI_2, -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * 1.5);
            } else {
                let a = t.angle.get() as f64;
                cr.arc(cx, cy, r, a, a + std::f64::consts::FRAC_PI_2);
            }
            stroke(cr);
        }
        Mood::Good => {
            if let Some((r, g, b)) = hex_rgb(GOOD_COLOR) {
                cr.set_source_rgba(r, g, b, t.good_alpha.get() as f64);
                cr.arc(cx, cy, 2.5, 0.0, std::f64::consts::PI * 2.0);
                fill(cr);
            }
        }
        Mood::Bad => {
            if let Some((r, g, b)) = hex_rgb(BAD_COLOR) {
                cr.set_source_rgba(r, g, b, 0.95);
                cr.set_line_width(1.6);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.move_to(cx - 3.0, cy - 3.0);
                cr.line_to(cx + 3.0, cy + 3.0);
                stroke(cr);
                cr.move_to(cx + 3.0, cy - 3.0);
                cr.line_to(cx - 3.0, cy + 3.0);
                stroke(cr);
            }
        }
        Mood::Bell => {
            cr.set_source_rgba(ar, ag, ab, 0.95);
            cr.set_line_width(1.3);
            cr.arc(cx, cy, 2.6, 0.0, std::f64::consts::PI * 2.0);
            stroke(cr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_chars_small() {
        assert_eq!(max_chars_for(0), 22);
        assert_eq!(max_chars_for(8), 22);
    }

    #[test]
    fn max_chars_medium() {
        assert_eq!(max_chars_for(9), 14);
        assert_eq!(max_chars_for(14), 14);
    }

    #[test]
    fn max_chars_large() {
        assert_eq!(max_chars_for(15), 8);
        assert_eq!(max_chars_for(100), 8);
    }

    #[test]
    fn ellipsize_short() {
        assert_eq!(ellipsize_middle("hello", 22), "hello");
    }

    #[test]
    fn ellipsize_exact() {
        assert_eq!(ellipsize_middle("1234567890123456789012", 22), "1234567890123456789012");
    }

    #[test]
    fn ellipsize_middle_basic() {
        let s = "abcdefghijklmnopqrstuvwxyz";
        let out = ellipsize_middle(s, 10);
        assert_eq!(out.chars().count(), 10);
        assert!(out.contains('\u{2026}'));
        assert!(out.starts_with("abcd"));
        assert!(out.ends_with("vwxyz"));
    }

    #[test]
    fn ellipsize_one() {
        assert_eq!(ellipsize_middle("abc", 1), "\u{2026}");
    }

    #[test]
    fn ellipsize_zero() {
        assert_eq!(ellipsize_middle("abc", 0), "abc");
    }

    #[test]
    fn order_move_before() {
        let o = vec![1, 2, 3, 4];
        assert_eq!(order_after_move(&o, 4, 2, true), vec![1, 4, 2, 3]);
    }

    #[test]
    fn order_move_after() {
        let o = vec![1, 2, 3, 4];
        assert_eq!(order_after_move(&o, 1, 3, false), vec![2, 3, 1, 4]);
    }

    #[test]
    fn order_move_same() {
        let o = vec![1, 2, 3];
        assert_eq!(order_after_move(&o, 2, 2, true), vec![1, 2, 3]);
    }

    #[test]
    fn order_move_missing_target() {
        let o = vec![1, 2, 3];
        assert_eq!(order_after_move(&o, 1, 9, true), vec![2, 3, 1]);
    }

    #[test]
    fn order_with_moves_to_index() {
        let o = vec![1, 2, 3, 4];
        assert_eq!(order_with(&o, 4, 0), vec![4, 1, 2, 3]);
        assert_eq!(order_with(&o, 1, 2), vec![2, 3, 1, 4]);
        assert_eq!(order_with(&o, 2, 99), vec![1, 3, 4, 2]);
        assert_eq!(order_with(&o, 9, 0), vec![1, 2, 3, 4]);
    }

    #[test]
    fn drop_place_left() {
        assert!(drop_place(10.0, 100.0));
        assert!(drop_place(49.9, 100.0));
    }

    #[test]
    fn drop_place_right() {
        assert!(!drop_place(50.0, 100.0));
        assert!(!drop_place(90.0, 100.0));
    }

    #[test]
    fn dropped_outside_rule() {
        assert!(!dropped_outside(None));
        assert!(!dropped_outside(Some(20)));
        assert!(!dropped_outside(Some(150)));
        assert!(dropped_outside(Some(151)));
    }

    #[test]
    fn parse_drag_id_ok() {
        assert_eq!(crate::handoff::parse_drag("vaanam-tab:42"), Some((42, 0)));
        assert_eq!(crate::handoff::parse_drag("vaanam-tab:42:1234"), Some((42, 1234)));
    }

    #[test]
    fn parse_drag_id_bad() {
        assert_eq!(crate::handoff::parse_drag("other:42"), None);
        assert_eq!(crate::handoff::parse_drag("vaanam-tab:x"), None);
        assert_eq!(crate::handoff::parse_drag("vaanam-tab:1:2:3"), None);
    }

    #[test]
    fn mood_text_all() {
        assert_eq!(mood_text(Mood::Idle), "idle");
        assert_eq!(mood_text(Mood::Running { frac: Some(0.42) }), "running 0.42");
        assert_eq!(mood_text(Mood::Running { frac: None }), "running");
        assert_eq!(mood_text(Mood::Good), "good");
        assert_eq!(mood_text(Mood::Bad), "bad");
        assert_eq!(mood_text(Mood::Bell), "bell");
    }

    #[test]
    fn tab_words_all_moods() {
        assert_eq!(tab_words("build", Mood::Idle, false, false), "build");
        assert_eq!(tab_words("build", Mood::Running { frac: None }, false, false), "build, running");
        assert_eq!(tab_words("build", Mood::Running { frac: Some(0.4) }, false, false), "build, running, 40 percent");
        assert_eq!(tab_words("build", Mood::Bad, false, false), "build, failed");
        assert_eq!(tab_words("build", Mood::Good, false, false), "build, done");
        assert_eq!(tab_words("build", Mood::Bell, false, false), "build, bell");
        assert_eq!(tab_words("work", Mood::Idle, true, false), "work, ssh");
        assert_eq!(tab_words("~", Mood::Idle, false, false), "home folder");
        assert_eq!(tab_words("/", Mood::Idle, false, false), "top folder");
        assert_eq!(tab_words("...", Mood::Idle, false, false), "tab");
        assert_eq!(tab_words("work", Mood::Idle, true, true), "work, ssh, session log");
        assert_eq!(tab_words("build", Mood::Idle, false, true), "build, session log");
    }

    #[test]
    fn tab_key_table() {
        assert_eq!(tab_key("Return", false), Some(TabKey::Select));
        assert_eq!(tab_key("KP_Enter", false), Some(TabKey::Select));
        assert_eq!(tab_key("space", false), Some(TabKey::Select));
        assert_eq!(tab_key("Delete", false), Some(TabKey::Close));
        assert_eq!(tab_key("F2", false), Some(TabKey::Rename));
        assert_eq!(tab_key("Left", false), Some(TabKey::FocusLeft));
        assert_eq!(tab_key("Right", false), Some(TabKey::FocusRight));
        assert_eq!(tab_key("Left", true), Some(TabKey::MoveLeft));
        assert_eq!(tab_key("Right", true), Some(TabKey::MoveRight));
        assert_eq!(tab_key("Home", false), Some(TabKey::First));
        assert_eq!(tab_key("End", false), Some(TabKey::Last));
        assert_eq!(tab_key("a", false), None);
    }

    #[test]
    fn hex_rgb_parses_and_rejects() {
        assert_eq!(hex_rgb("#7fe0a8"), Some((127.0 / 255.0, 224.0 / 255.0, 168.0 / 255.0)));
        assert_eq!(hex_rgb("nope"), None);
    }

    #[test]
    fn mood_predicates() {
        assert!(Mood::Idle.is_idle());
        assert!(Mood::Running { frac: None }.is_running_unknown());
        assert!(!Mood::Running { frac: Some(0.5) }.is_running_unknown());
        assert!(Mood::Good.is_good());
        assert!(Mood::Bad.is_bad());
        assert!(Mood::Bell.is_bell());
    }

    #[test]
    #[ignore = "needs a screen; run alone"]
    fn smoke_builds_and_removes() {
        if gtk4::init().is_err() {
            return;
        }
        let line = TabStrip::smoke();
        // `smoke()` removes its only tab, so the strip is empty at the end.
        assert!(line.starts_with("TABS n=0"), "unexpected state line: {:?}", line);
    }

    #[test]
    fn smoke_uses_all_helpers() {
        let _ = max_chars_for(3);
        let _ = ellipsize_middle("abcdef", 4);
        let _ = order_after_move(&[1, 2], 1, 2, true);
        let _ = drop_place(1.0, 10.0);
        let _ = crate::handoff::parse_drag("vaanam-tab:1");
        let _ = mood_text(Mood::Idle);
        let _ = Mood::Idle.is_idle();
        let _ = Mood::Running { frac: None }.is_running_unknown();
        let _ = Mood::Good.is_good();
        let _ = Mood::Bad.is_bad();
        let _ = Mood::Bell.is_bell();
    }
}
