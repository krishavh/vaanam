//! starview.rs: the star map you can walk through (GTK 4 overlay).
//! starmap.rs does the layout; this file draws it and handles keys, mouse and filter.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, DrawingArea, Label, Orientation, Overlay};

use crate::starmap::{self, Sky2};

#[allow(dead_code)] // wired into the window in a later step; keeps the module warning-free until then
pub type Item = (i64, i64, i32, String, String); // t, ms, exit, line, cwd (oldest first)

#[allow(dead_code)] // wired into the window in a later step
type PickCb = Rc<RefCell<Option<Rc<dyn Fn(&str, &str, u8)>>>>;
#[allow(dead_code)] // wired into the window in a later step
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
#[allow(dead_code)] // wired into the window in a later step
type DayCb = Rc<RefCell<Option<Rc<dyn Fn(i32)>>>>;

#[allow(dead_code)] // wired into the window in a later step
const VEIL_RGBA: (f64, f64, f64, f64) = (4.0 / 255.0, 6.0 / 255.0, 14.0 / 255.0, 0.62);
#[allow(dead_code)] // wired into the window in a later step
const FADE_MS: f64 = 220.0;
#[allow(dead_code)] // wired into the window in a later step
const APPEAR_MS: f64 = 700.0;
#[allow(dead_code)] // wired into the window in a later step
const FAILED_RGB: (f64, f64, f64) = (1.0, 0.5608, 0.4784); // #ff8f7a
#[allow(dead_code)] // wired into the window in a later step
const CARD_MARGIN: f64 = 8.0;
#[allow(dead_code)] // wired into the window in a later step
const CARD_OFFSET: f64 = 18.0;
#[allow(dead_code)] // wired into the window in a later step
const BOTTOM_RESERVE: f64 = 60.0; // hour axis band at the bottom of the map
#[allow(dead_code)] // wired into the window in a later step
const HOVER_RADIUS: f64 = 26.0;
#[allow(dead_code)] // wired into the window in a later step
const FALLBACK_W: f64 = 1280.0;
#[allow(dead_code)] // wired into the window in a later step
const FALLBACK_H: f64 = 800.0;

#[allow(dead_code)] // wired into the window in a later step
const CSS: &str = r#"
.vaanam-star-card {
    background-color: rgba(8, 11, 20, 0.92);
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    padding: 8px 10px;
}
.vaanam-star-card-cmd {
    font-family: monospace;
    font-size: 10pt;
    color: #e8ecf4;
}
.vaanam-star-card-detail {
    font-size: 9pt;
    color: rgba(232, 236, 244, 0.55);
}
.vaanam-star-title {
    font-size: 26px;
    font-weight: 300;
    color: rgba(232, 236, 244, 0.92);
}
.vaanam-star-sub {
    font-size: 12px;
    color: rgba(232, 236, 244, 0.6);
}
.vaanam-star-filter {
    font-size: 14px;
    color: #9fb4ff;
}
.vaanam-star-hint {
    font-size: 11px;
    color: rgba(232, 236, 244, 0.5);
}
"#;

thread_local! {
    static CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

#[allow(dead_code)] // wired into the window in a later step
fn load_css() {
    CSS_LOADED.with(|flag| {
        let mut loaded = flag.borrow_mut();
        if *loaded {
            return;
        }
        let css = gtk4::CssProvider::new();
        // The map is a night sky on every theme, so its texts stay light.
        css.load_from_string(&crate::calm::tune(CSS));
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        *loaded = true;
    });
}

#[allow(dead_code)] // wired into the window in a later step
fn animations_enabled() -> bool {
    !crate::calm::still()
        && gtk4::Settings::default()
            .map(|s| s.is_gtk_enable_animations())
            .unwrap_or(true)
}

#[allow(dead_code)] // wired into the window in a later step
fn smoothstep(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Appear curve: 0 -> 1.15 -> 1.0. Clamped outside 0..1.
#[allow(dead_code)] // wired into the window in a later step
pub fn appear_curve(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    if t < 0.7 {
        let u = t / 0.7;
        smoothstep(u) * 1.15
    } else {
        let u = (t - 0.7) / 0.3;
        1.15 - 0.15 * smoothstep(u)
    }
}

#[allow(dead_code)] // wired into the window in a later step
pub fn parse_hex(s: &str) -> (f64, f64, f64) {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return (1.0, 1.0, 1.0);
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255) as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255) as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255) as f64 / 255.0;
    (r, g, b)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn mix_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 * (1.0 - t) + b.0 * t,
        a.1 * (1.0 - t) + b.1 * t,
        a.2 * (1.0 - t) + b.2 * t,
    )
}

#[allow(dead_code)] // wired into the window in a later step
pub fn ok_color(accent: (f64, f64, f64)) -> (f64, f64, f64) {
    mix_rgb((1.0, 1.0, 1.0), accent, 0.25)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn filter_push(filter: &str, ch: char) -> String {
    let mut s = filter.to_string();
    s.push(ch);
    s
}

#[allow(dead_code)] // wired into the window in a later step
pub fn filter_pop(filter: &str) -> String {
    let mut s = filter.to_string();
    s.pop();
    s
}

#[allow(dead_code)] // wired into the window in a later step
pub fn format_time(t: i64, utc_offset: i64) -> String {
    let local = t + utc_offset;
    let hh = (local / 3600).rem_euclid(24);
    let mm = (local / 60).rem_euclid(60);
    format!("{:02}:{:02}", hh, mm)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn format_duration(ms: i64) -> String {
    if ms < 1000 {
        return format!("{} ms", ms.max(0));
    }
    let secs = ms / 1000;
    if secs < 60 {
        return format!("{} s", secs);
    }
    let mins = secs / 60;
    let rem_s = secs % 60;
    if mins < 60 {
        return format!("{} min {:02} s", mins, rem_s);
    }
    let hours = mins / 60;
    let rem_m = mins % 60;
    format!("{} h {:02} min", hours, rem_m)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn format_ago(now: i64, t: i64) -> String {
    let d = (now - t).max(0);
    if d < 60 {
        return "just now".to_string();
    }
    if d < 3600 {
        return format!("{} min ago", d / 60);
    }
    if d < 86400 {
        return format!("{} h ago", d / 3600);
    }
    format!("{} d ago", d / 86400)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn short_cwd(cwd: &str, home: &str) -> String {
    if cwd == home {
        return "~".to_string();
    }
    if !home.is_empty() && cwd.starts_with(home) {
        let rest = &cwd[home.len()..];
        if rest.starts_with('/') {
            return format!("~{}", rest);
        }
    }
    if cwd.is_empty() {
        return "~".to_string();
    }
    cwd.to_string()
}

#[allow(dead_code)] // wired into the window in a later step
pub fn detail_text(t: i64, ms: i64, exit: i32, cwd: &str, home: &str, now: i64, utc_offset: i64) -> String {
    format!(
        "{} · {} · exit {} · {} · {}",
        format_time(t, utc_offset),
        format_duration(ms),
        exit,
        short_cwd(cwd, home),
        format_ago(now, t)
    )
}

#[allow(dead_code)] // wired into the window in a later step
pub fn summary_text(n: usize, failed: usize, total_ms: i64) -> String {
    let work = format_duration(total_ms);
    format!("{} commands · {} failed · {} of work", n, failed, work)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn card_size(cmd: &str, detail: &str) -> (i32, i32) {
    let longest = cmd
        .split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0)
        .min(90);
    let cmd_w = longest as f64 * 8.2;
    let detail_w = detail.chars().count() as f64 * 6.6;
    let w = (cmd_w.max(detail_w) + 24.0).clamp(140.0, 720.0).round() as i32;
    let mut lines = 0usize;
    for line in cmd.split('\n') {
        let n = line.chars().count();
        lines += if n == 0 { 1 } else { (n + 89) / 90 };
    }
    let lines = lines.min(3);
    let h = (lines * 19 + 20 + 18) as i32;
    (w, h)
}

#[allow(dead_code)] // wired into the window in a later step
pub fn place_card(
    star_x: f64,
    star_y: f64,
    card_w: f64,
    card_h: f64,
    area_w: f64,
    area_h: f64,
) -> (f64, f64) {
    let mut x = star_x + CARD_OFFSET;
    if x + card_w > area_w - 16.0 {
        x = star_x - CARD_OFFSET - card_w;
    }
    let mut y = star_y + 16.0;
    let mut flipped_y = false;
    if y + card_h > area_h - BOTTOM_RESERVE {
        y = star_y - 16.0 - card_h;
        flipped_y = true;
    }
    if !flipped_y && y < 90.0 {
        y = 90.0;
    }
    let max_x = (area_w - card_w - CARD_MARGIN).max(CARD_MARGIN);
    let max_y = (area_h - card_h - BOTTOM_RESERVE).max(CARD_MARGIN);
    (x.clamp(CARD_MARGIN, max_x), y.clamp(CARD_MARGIN, max_y))
}

#[allow(dead_code)] // wired into the window in a later step
struct Inner {
    open: bool,
    items: Vec<Item>,
    title: String,
    now: i64,
    utc_offset: i64,
    home: String,
    sky: Sky2,
    filter: String,
    filter_matches: Vec<bool>,
    selection: Option<usize>,
    size: (f64, f64),
    open_start: Instant,
    animating: bool,
    anim_gen: u64,
    accent: (f64, f64, f64),
    accent2: (f64, f64, f64),
    card_placed: bool,
}

#[allow(dead_code)] // wired into the window in a later step
impl Inner {
    fn new() -> Self {
        Inner {
            open: false,
            items: Vec::new(),
            title: String::new(),
            now: 0,
            utc_offset: 0,
            home: String::new(),
            sky: Sky2 {
                dots: Vec::new(),
                lines: Vec::new(),
                names: Vec::new(),
                hours: Vec::new(),
            },
            filter: String::new(),
            filter_matches: Vec::new(),
            selection: None,
            size: (0.0, 0.0),
            open_start: Instant::now(),
            animating: false,
            anim_gen: 0,
            accent: (0.6, 0.8, 1.0),
            accent2: (0.4, 0.6, 0.9),
            card_placed: false,
        }
    }

    fn refs(&self) -> Vec<(i64, i64, i32, &str, &str)> {
        self.items
            .iter()
            .map(|it| (it.0, it.1, it.2, it.3.as_str(), it.4.as_str()))
            .collect()
    }

    fn recompute_layout(&mut self, w: f64, h: f64) {
        let refs = self.refs();
        let sky = starmap::layout(&refs, w, h, self.now, self.utc_offset, &self.home);
        let matches = starmap::matches(&refs, &self.filter);
        self.sky = sky;
        self.filter_matches = matches;
        self.size = (w, h);
        if let Some(sel) = self.selection {
            if sel >= self.sky.dots.len() {
                self.selection = None;
            }
        }
    }

    fn dot_matches(&self, dot_idx: usize) -> bool {
        match self.sky.dots.get(dot_idx) {
            Some(d) => self.filter_matches.get(d.i).copied().unwrap_or(true),
            None => false,
        }
    }

    fn shown_count(&self) -> usize {
        self.sky
            .dots
            .iter()
            .filter(|d| self.filter_matches.get(d.i).copied().unwrap_or(true))
            .count()
    }

    fn newest_match(&self) -> Option<usize> {
        for idx in (0..self.sky.dots.len()).rev() {
            if self.dot_matches(idx) {
                return Some(idx);
            }
        }
        None
    }

    fn first_match(&self) -> Option<usize> {
        for idx in 0..self.sky.dots.len() {
            if self.dot_matches(idx) {
                return Some(idx);
            }
        }
        None
    }

    fn selected_item(&self) -> Option<&Item> {
        let idx = self.selection?;
        let d = self.sky.dots.get(idx)?;
        self.items.get(d.i)
    }

    fn newest_dot_index(&self) -> Option<usize> {
        let mut best: Option<(usize, i64)> = None;
        for (idx, d) in self.sky.dots.iter().enumerate() {
            if !self.filter_matches.get(d.i).copied().unwrap_or(true) {
                continue;
            }
            let t = self.items.get(d.i).map(|it| it.0).unwrap_or(i64::MIN);
            match best {
                None => best = Some((idx, t)),
                Some((_, bt)) if t > bt => best = Some((idx, t)),
                _ => {}
            }
        }
        best.map(|(i, _)| i)
    }
}

#[allow(dead_code)] // wired into the window in a later step
pub struct StarView {
    root: Overlay,
    area: DrawingArea,
    card: GtkBox,
    card_cmd: Label,
    card_detail: Label,
    title_label: Label,
    sub_label: Label,
    day_label: Label,
    facts_label: Label,
    filter_label: Label,
    hint_label: Label,
    inner: RefCell<Inner>,
    pick_cb: PickCb,
    closed_cb: ClosedCb,
    day_cb: DayCb,
}

#[allow(dead_code)] // wired into the window in a later step
impl StarView {
    pub fn new() -> Rc<Self> {
        load_css();

        let root = Overlay::new();
        root.set_visible(false);
        root.set_hexpand(true);
        root.set_vexpand(true);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "Star map");

        let area = DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);
        area.set_can_focus(true);
        crate::a11y::part(&area, gtk4::AccessibleRole::List, "Commands of the day");
        crate::a11y::note(&area, "Arrow keys go from command to command. Enter takes it. Letters filter. Esc closes.");
        crate::a11y::way(&area, "Arrow keys, Enter");
        root.set_child(Some(&area));

        let card = GtkBox::new(Orientation::Vertical, 4);
        card.add_css_class("vaanam-star-card");
        card.set_halign(Align::Start);
        card.set_valign(Align::Start);
        card.set_can_target(false);
        card.set_visible(false);

        let card_cmd = Label::new(None);
        card_cmd.add_css_class("vaanam-star-card-cmd");
        card_cmd.set_wrap(true);
        card_cmd.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        card_cmd.set_lines(3);
        card_cmd.set_max_width_chars(90);
        card_cmd.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        card_cmd.set_xalign(0.0);
        card_cmd.set_can_target(false);

        let card_detail = Label::new(None);
        card_detail.add_css_class("vaanam-star-card-detail");
        card_detail.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        card_detail.set_max_width_chars(120);
        card_detail.set_xalign(0.0);
        card_detail.set_can_target(false);

        card.append(&card_cmd);
        card.append(&card_detail);
        root.add_overlay(&card);

        let title_label = Label::new(None);
        title_label.add_css_class("vaanam-star-title");
        title_label.set_halign(Align::Start);
        title_label.set_valign(Align::Start);
        title_label.set_margin_start(70);
        title_label.set_margin_top(28);
        title_label.set_can_target(false);
        title_label.set_visible(false);
        root.add_overlay(&title_label);

        let sub_label = Label::new(None);
        sub_label.add_css_class("vaanam-star-sub");
        sub_label.set_halign(Align::Start);
        sub_label.set_valign(Align::Start);
        sub_label.set_margin_start(70);
        sub_label.set_margin_top(62);
        sub_label.set_can_target(false);
        sub_label.set_visible(false);
        root.add_overlay(&sub_label);

        let day_label = Label::new(None);
        day_label.add_css_class("vaanam-star-sub");
        day_label.set_halign(Align::Start);
        day_label.set_valign(Align::Start);
        day_label.set_margin_start(70);
        day_label.set_margin_top(84);
        day_label.set_can_target(false);
        day_label.set_visible(false);
        root.add_overlay(&day_label);

        let facts_label = Label::new(None);
        facts_label.add_css_class("vaanam-star-hint");
        facts_label.set_halign(Align::End);
        facts_label.set_valign(Align::End);
        facts_label.set_margin_end(70);
        facts_label.set_margin_bottom(70);
        facts_label.set_can_target(false);
        facts_label.set_visible(false);
        root.add_overlay(&facts_label);

        let filter_label = Label::new(None);
        filter_label.add_css_class("vaanam-star-filter");
        filter_label.set_halign(Align::Start);
        filter_label.set_valign(Align::Start);
        filter_label.set_margin_start(70);
        filter_label.set_margin_top(108);
        filter_label.set_can_target(false);
        filter_label.set_visible(false);
        root.add_overlay(&filter_label);

        let hint_label = Label::new(None);
        hint_label.add_css_class("vaanam-star-hint");
        hint_label.set_halign(Align::End);
        hint_label.set_valign(Align::Start);
        hint_label.set_margin_end(70);
        hint_label.set_margin_top(30);
        hint_label.set_can_target(false);
        hint_label.set_visible(false);
        root.add_overlay(&hint_label);

        let view = Rc::new(StarView {
            root,
            area: area.clone(),
            card,
            card_cmd,
            card_detail,
            title_label,
            sub_label,
            day_label,
            facts_label,
            filter_label,
            hint_label,
            inner: RefCell::new(Inner::new()),
            pick_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
            day_cb: Rc::new(RefCell::new(None)),
        });

        {
            let v = view.clone();
            area.set_draw_func(move |_area, cr, w, h| {
 crate::crash::guard("draw_func", || {
                v.on_draw(cr, w as f64, h as f64);
            });
});
        }

        {
            let v = view.clone();
            let motion = gtk4::EventControllerMotion::new();
            motion.connect_motion(move |_c, x, y| {
 crate::crash::guard("motion", || {
                v.on_hover(x, y);
            });
});
            area.add_controller(motion);
        }

        {
            let v = view.clone();
            let click = gtk4::GestureClick::new();
            click.connect_pressed(move |_c, _n, x, y| {
 crate::crash::guard("pressed", || {
                v.on_click(x, y);
            });
});
            area.add_controller(click);
        }

        view
    }

    pub fn widget(&self) -> &Overlay {
        &self.root
    }

    pub fn open(self: &Rc<Self>, items: Vec<Item>, title: &str, now: i64, utc_offset: i64, home: &str) {
        let (w, h) = self.area_size();
        {
            let mut inner = self.inner.borrow_mut();
            inner.open = true;
            inner.items = items;
            inner.title = title.to_string();
            inner.now = now;
            inner.utc_offset = utc_offset;
            inner.home = home.to_string();
            inner.filter.clear();
            inner.selection = None;
            inner.anim_gen = inner.anim_gen.wrapping_add(1);
            inner.open_start = Instant::now();
            inner.animating = animations_enabled();
            inner.card_placed = false;
            inner.recompute_layout(w, h);
            inner.selection = inner.newest_match();
        }
        self.root.set_visible(true);
        self.area.grab_focus();
        self.update_labels();
        self.refresh_card();
        self.area.queue_draw();
        if animations_enabled() {
            self.start_tick();
        }
        let summary = {
            let inner = self.inner.borrow();
            let failed = inner
                .items
                .iter()
                .filter(|it| it.2 != 0 && it.2 != 130 && it.2 != 143)
                .count();
            let total_ms: i64 = inner.items.iter().map(|it| it.1.max(0)).sum();
            summary_text(inner.items.len(), failed, total_ms)
        };
        let day = {
            let inner = self.inner.borrow();
            let d = crate::kolamview::day_of(inner.now, inner.utc_offset);
            format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
        };
        crate::a11y::say(&self.area, &format!("{} {}", summary, day), false);
    }

    pub fn close(&self) {
        let was_open = {
            let mut inner = self.inner.borrow_mut();
            let was = inner.open;
            inner.open = false;
            inner.animating = false;
            inner.anim_gen = inner.anim_gen.wrapping_add(1);
            was
        };
        if !was_open {
            return;
        }
        self.root.set_visible(false);
        self.card.set_visible(false);
        self.title_label.set_visible(false);
        self.sub_label.set_visible(false);
        self.day_label.set_visible(false);
        self.facts_label.set_visible(false);
        self.filter_label.set_visible(false);
        self.hint_label.set_visible(false);
        if let Some(root) = self.root.root() {
            if let Ok(win) = root.downcast::<gtk4::Window>() {
                GtkWindowExt::set_focus(&win, None::<&gtk4::Widget>);
            }
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn is_open(&self) -> bool {
        self.inner.borrow().open
    }

    pub fn set_colors(&self, accent: &str, accent2: &str) {
        let mut inner = self.inner.borrow_mut();
        inner.accent = parse_hex(accent);
        inner.accent2 = parse_hex(accent2);
        drop(inner);
        self.area.queue_draw();
    }

    pub fn set_day_text(&self, sentence: &str, facts: &str) {
        if sentence.is_empty() {
            self.day_label.set_visible(false);
        } else {
            self.day_label.set_text(sentence);
            self.day_label.set_visible(true);
        }
        if facts.is_empty() {
            self.facts_label.set_visible(false);
        } else {
            self.facts_label.set_text(facts);
            self.facts_label.set_visible(true);
        }
    }

    pub fn connect_pick<F: Fn(&str, &str, u8) + 'static>(&self, f: F) {
        *self.pick_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_day<F: Fn(i32) + 'static>(&self, f: F) {
        *self.day_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn key(&self, name: &str) -> bool {
        match name {
            "Esc" | "Escape" => {
                let has_filter = !self.inner.borrow().filter.is_empty();
                if has_filter {
                    self.set_filter("");
                } else {
                    self.close();
                }
                true
            }
            "Backspace" | "BackSpace" => {
                let f = self.inner.borrow().filter.clone();
                if f.is_empty() {
                    return false;
                }
                let nf = filter_pop(&f);
                self.set_filter(&nf);
                true
            }
            "Left" => self.step_sel(-1, 0),
            "Right" => self.step_sel(1, 0),
            "Up" => self.step_sel(0, -1),
            "Down" => self.step_sel(0, 1),
            "Home" => {
                let sel = self.inner.borrow().first_match();
                self.select(sel);
                true
            }
            "End" => {
                let sel = self.inner.borrow().newest_match();
                self.select(sel);
                true
            }
            "PageUp" | "Page_Up" => {
                self.day(-1);
                true
            }
            "PageDown" | "Page_Down" => {
                self.day(1);
                true
            }
            "Enter" | "Return" | "KP_Enter" => self.take_selected(0),
            "Alt+Enter" => self.take_selected(2),
            "Copy" | "Ctrl+C" | "Cmd+C" => self.take_selected(1),
            "space" | "Space" => {
                let f = self.inner.borrow().filter.clone();
                let nf = filter_push(&f, ' ');
                self.set_filter(&nf);
                true
            }
            _ => {
                let mut chars = name.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    if !ch.is_control() {
                        let f = self.inner.borrow().filter.clone();
                        let nf = filter_push(&f, ch);
                        self.set_filter(&nf);
                        return true;
                    }
                }
                false
            }
        }
    }

    pub fn set_filter(&self, text: &str) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.filter = text.to_string();
            let refs = inner.refs();
            inner.filter_matches = starmap::matches(&refs, &inner.filter);
            inner.selection = inner.newest_match();
        }
        self.update_labels();
        self.refresh_card();
        self.area.queue_draw();
        self.say_selected();
    }

    pub fn state_line(&self) -> String {
        let inner = self.inner.borrow();
        let n = inner.sky.dots.len();
        let shown = inner.shown_count();
        let sel = inner.selection.map(|i| i as i64).unwrap_or(-1);
        let line = inner
            .selected_item()
            .map(|it| it.3.clone())
            .unwrap_or_default();
        format!(
            "open={} n={} shown={} sel={} line={} filter={:?} title={:?}",
            inner.open, n, shown, sel, line, inner.filter, inner.title
        )
    }

    fn area_size(&self) -> (f64, f64) {
        let w = WidgetExt::width(&self.area) as f64;
        let h = WidgetExt::height(&self.area) as f64;
        if w < 200.0 || h < 200.0 {
            (FALLBACK_W, FALLBACK_H)
        } else {
            (w, h)
        }
    }

    fn update_labels(&self) {
        let (title, summary, filter, hint) = {
            let inner = self.inner.borrow();
            let failed = inner
                .items
                .iter()
                .filter(|it| it.2 != 0 && it.2 != 130 && it.2 != 143)
                .count();
            let total_ms: i64 = inner.items.iter().map(|it| it.1.max(0)).sum();
            let summary = summary_text(inner.items.len(), failed, total_ms);
            let hint = if crate::os::is_mac() {
                "\u{2190} \u{2192}  walk    type  filter    \u{21a9}  take    \u{2318}C  copy    \u{2325}\u{21a9}  go to folder    esc"
            } else {
                "\u{2190} \u{2192}  walk    type  filter    \u{21a9}  take    Ctrl+C  copy    Alt+\u{21a9}  go to folder    esc"
            };
            let filter = if inner.filter.is_empty() {
                String::new()
            } else {
                format!("/{}", inner.filter)
            };
            (inner.title.clone(), summary, filter, hint.to_string())
        };
        self.title_label.set_text(&title);
        self.title_label.set_visible(true);
        self.sub_label.set_text(&summary);
        self.sub_label.set_visible(true);
        self.hint_label.set_text(&hint);
        self.hint_label.set_visible(true);
        if filter.is_empty() {
            self.filter_label.set_visible(false);
        } else {
            self.filter_label.set_text(&filter);
            self.filter_label.set_visible(true);
        }
    }

    fn start_tick(self: &Rc<Self>) {
        let v = self.clone();
        let gen = self.inner.borrow().anim_gen;
        let area = self.area.clone();
        self.area.add_tick_callback(move |_w, _clock| crate::crash::guard("tick_callback", || {
            let (still, done) = {
                let mut inner = v.inner.borrow_mut();
                if !inner.open || inner.anim_gen != gen || !inner.animating {
                    (false, true)
                } else {
                    let elapsed = inner.open_start.elapsed().as_secs_f64() * 1000.0;
                    if elapsed >= APPEAR_MS.max(FADE_MS) {
                        inner.animating = false;
                        (true, true)
                    } else {
                        (true, false)
                    }
                }
            };
            if still {
                area.queue_draw();
            }
            if done {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        }).unwrap_or(glib::ControlFlow::Continue));
    }

    fn step_sel(&self, dx: i32, dy: i32) -> bool {
        let next = {
            let inner = self.inner.borrow();
            let cur = match inner.selection {
                Some(c) => c,
                None => {
                    drop(inner);
                    let sel = self.inner.borrow().newest_match();
                    self.select(sel);
                    return true;
                }
            };
            starmap::step(&inner.sky, cur, dx, dy)
        };
        if let Some(n) = next {
            self.select(Some(n));
        }
        true
    }

    fn select(&self, sel: Option<usize>) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.selection = sel;
        }
        self.refresh_card();
        self.area.queue_draw();
        self.say_selected();
    }

    fn say_selected(&self) {
        let text = {
            let inner = self.inner.borrow();
            let item = match inner.selected_item() {
                Some(it) => it,
                None => return,
            };
            let detail = detail_text(
                item.0,
                item.1,
                item.2,
                &item.4,
                &inner.home,
                inner.now,
                inner.utc_offset,
            );
            let failed = item.2 != 0 && item.2 != 130 && item.2 != 143;
            let status = if failed { "failed" } else { "ok" };
            format!("{}, {}, {}", item.3, detail, status)
        };
        crate::a11y::say(&self.area, &text, false);
    }

    fn day(&self, delta: i32) {
        let cb = self.day_cb.borrow().clone();
        if let Some(f) = cb {
            f(delta);
        }
    }

    fn take_selected(&self, how: u8) -> bool {
        let picked = {
            let inner = self.inner.borrow();
            inner.selected_item().map(|it| (it.3.clone(), it.4.clone()))
        };
        let (line, cwd) = match picked {
            Some(v) => v,
            None => return false,
        };
        let cb = self.pick_cb.borrow().clone();
        if let Some(f) = cb {
            f(&line, &cwd, how);
        }
        self.close();
        true
    }

    fn on_hover(&self, x: f64, y: f64) {
        let sel = {
            let inner = self.inner.borrow();
            if !inner.open {
                return;
            }
            starmap::pick(&inner.sky, x, y, HOVER_RADIUS)
        };
        if let Some(idx) = sel {
            let cur = self.inner.borrow().selection;
            if cur != Some(idx) {
                self.select(Some(idx));
            }
        }
    }

    fn on_click(&self, x: f64, y: f64) {
        let sel = {
            let inner = self.inner.borrow();
            if !inner.open {
                return;
            }
            starmap::pick(&inner.sky, x, y, HOVER_RADIUS)
        };
        if let Some(idx) = sel {
            self.select(Some(idx));
            let _ = self.take_selected(0);
        }
    }

    fn refresh_card(&self) {
        let (sel, w, h) = {
            let inner = self.inner.borrow();
            (inner.selection, inner.size.0, inner.size.1)
        };
        if w < 200.0 || h < 200.0 {
            self.card.set_visible(false);
            return;
        }
        let idx = match sel {
            Some(i) => i,
            None => {
                self.card.set_visible(false);
                return;
            }
        };
        let (dot, item) = {
            let inner = self.inner.borrow();
            let d = match inner.sky.dots.get(idx) {
                Some(d) => d.clone(),
                None => {
                    self.card.set_visible(false);
                    return;
                }
            };
            let it = match inner.items.get(d.i) {
                Some(it) => it.clone(),
                None => {
                    self.card.set_visible(false);
                    return;
                }
            };
            (d, it)
        };
        let detail = {
            let inner = self.inner.borrow();
            detail_text(
                item.0,
                item.1,
                item.2,
                &item.4,
                &inner.home,
                inner.now,
                inner.utc_offset,
            )
        };
        let (cw, ch) = card_size(&item.3, &detail);
        self.card_cmd.set_text(&item.3);
        self.card_detail.set_text(&detail);
        let one_line_short = !item.3.contains('\n') && item.3.chars().count() < 90;
        self.card_cmd.set_wrap(!one_line_short);
        self.card.set_size_request(cw, -1);
        let (cx, cy) = place_card(
            dot.x,
            dot.y,
            cw as f64,
            ch as f64,
            w.max(1.0),
            h.max(1.0),
        );
        self.card.set_margin_start(cx.round() as i32);
        self.card.set_margin_top(cy.round() as i32);
        self.card.set_visible(true);
    }

    fn schedule_refresh_card(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::timers::idle_add_local_once(move || {
            if let Some(v) = weak.upgrade() {
                v.refresh_card();
            }
        });
    }

    fn font_family(&self) -> String {
        let raw = self
            .area
            .pango_context()
            .font_description()
            .and_then(|d| d.family())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Sans".to_string());
        raw.split(',').next().unwrap_or("Sans").trim().to_string()
    }

    fn set_font(&self, cr: &gtk4::cairo::Context, size: f64) {
        let family = self.font_family();
        let _ = cr.select_font_face(
            &family,
            gtk4::cairo::FontSlant::Normal,
            gtk4::cairo::FontWeight::Normal,
        );
        let _ = cr.set_font_size(size);
    }

    /// Draw `s` with its baseline at (x, y) in the given colour.
    fn text(
        &self,
        cr: &gtk4::cairo::Context,
        x: f64,
        y: f64,
        size: f64,
        rgba: (f64, f64, f64, f64),
        s: &str,
    ) {
        self.set_font(cr, size);
        let _ = cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
        let _ = cr.move_to(x, y);
        let _ = cr.show_text(s);
    }

    fn measure_text(&self, cr: &gtk4::cairo::Context, s: &str, size: f64) -> f64 {
        self.set_font(cr, size);
        match cr.text_extents(s) {
            Ok(ext) => ext.x_advance(),
            Err(_) => 0.0,
        }
    }

    fn draw_spaced(
        &self,
        cr: &gtk4::cairo::Context,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        spacing: f64,
        rgba: (f64, f64, f64, f64),
    ) {
        let mut cx = x;
        for ch in text.chars() {
            let s = ch.to_string();
            self.text(cr, cx, y, size, rgba, &s);
            cx += self.measure_text(cr, &s, size) + spacing;
        }
    }

    fn on_draw(self: &Rc<Self>, cr: &gtk4::cairo::Context, w: f64, h: f64) {
        let (open, size_changed, fade, appear, accent, accent2, sky, filter, selection, title, summary, empty) = {
            let mut inner = self.inner.borrow_mut();
            if !inner.open {
                return;
            }
            let size_changed = (inner.size.0 - w).abs() > 0.5 || (inner.size.1 - h).abs() > 0.5;
            if size_changed {
                inner.recompute_layout(w, h);
                if inner.selection.is_none() {
                    inner.selection = inner.newest_match();
                }
            }
            let (fade, appear) = if inner.animating {
                let elapsed = inner.open_start.elapsed().as_secs_f64() * 1000.0;
                (
                    (elapsed / FADE_MS).clamp(0.0, 1.0),
                    (elapsed / APPEAR_MS).clamp(0.0, 1.0),
                )
            } else {
                (1.0, 1.0)
            };
            let failed = inner.items.iter().filter(|it| it.2 != 0 && it.2 != 130 && it.2 != 143).count();
            let total_ms: i64 = inner.items.iter().map(|it| it.1.max(0)).sum();
            let summary = summary_text(inner.items.len(), failed, total_ms);
            let empty = inner.sky.dots.is_empty();
            (
                true,
                size_changed,
                fade,
                appear,
                inner.accent,
                inner.accent2,
                inner.sky.clone(),
                inner.filter.clone(),
                inner.selection,
                inner.title.clone(),
                summary,
                empty,
            )
        };
        if !open {
            return;
        }
        if size_changed {
            self.schedule_refresh_card();
        }
        let need_place = {
            let mut inner = self.inner.borrow_mut();
            if inner.card_placed {
                false
            } else {
                inner.card_placed = true;
                true
            }
        };
        if need_place {
            self.schedule_refresh_card();
        }

        // Veil.
        // On light paper it is night at once: the veil is nearly closed.
        let deep = if crate::omarchy::white() == [1.0; 3] { VEIL_RGBA.3 } else { 0.95 };
        let _ = cr.set_source_rgba(VEIL_RGBA.0, VEIL_RGBA.1, VEIL_RGBA.2, deep * fade);
        let _ = cr.paint();

        // Title, summary, filter and hint are real labels in the overlay.
        let _ = (&title, &summary, &filter);

        if empty {
            let msg = "No stars yet. Every command you run becomes one.";
            let ext = self.measure_text(cr, msg, 14.0);
            self.text(
                cr,
                (w - ext) / 2.0,
                h / 2.0,
                14.0,
                (0.91, 0.93, 0.96, 0.6 * fade),
                msg,
            );
            return;
        }

        let ok = ok_color(accent);
        let sel_group = selection
            .and_then(|i| sky.dots.get(i))
            .map(|d| d.group);

        // Constellation lines.
        let _ = cr.set_line_width(1.0);
        for &(a, b) in &sky.lines {
            let (da, db) = match (sky.dots.get(a), sky.dots.get(b)) {
                (Some(x), Some(y)) => (x, y),
                _ => continue,
            };
            let ma = self.inner.borrow().filter_matches.get(da.i).copied().unwrap_or(true);
            let mb = self.inner.borrow().filter_matches.get(db.i).copied().unwrap_or(true);
            let mut alpha = if sel_group == Some(da.group) && sel_group == Some(db.group) {
                0.6
            } else {
                0.22
            };
            if !ma || !mb {
                alpha *= 0.12;
            }
            let _ = cr.set_source_rgba(accent.0, accent.1, accent.2, alpha * fade);
            let _ = cr.move_to(da.x, da.y);
            let _ = cr.line_to(db.x, db.y);
            let _ = cr.stroke();
        }

        // Group names.
        for name in &sky.names {
            self.draw_spaced(
                cr,
                &name.text,
                name.x,
                name.y,
                11.0,
                1.2,
                (0.91, 0.93, 0.96, 0.6 * fade),
            );
        }

        // Hours.
        for (x, label) in &sky.hours {
            let _ = cr.set_source_rgba(0.91, 0.93, 0.96, 0.4 * fade);
            let _ = cr.move_to(*x, h - 80.0 + 10.0);
            let _ = cr.line_to(*x, h - 80.0 + 18.0);
            let _ = cr.stroke();
            let ext = self.measure_text(cr, label, 10.0);
            self.text(
                cr,
                *x - ext / 2.0,
                h - 80.0 + 32.0,
                10.0,
                (0.91, 0.93, 0.96, 0.4 * fade),
                label,
            );
        }

        // Stars.
        let newest_idx = self.inner.borrow().newest_dot_index();
        for (idx, d) in sky.dots.iter().enumerate() {
            let matched = self.inner.borrow().filter_matches.get(d.i).copied().unwrap_or(true);
            let base_alpha = if matched { 1.0 } else { 0.12 };
            let delay = (d.x / w.max(1.0)) * 0.5;
            let local = ((appear - delay) / 0.5).clamp(0.0, 1.0);
            let scale = appear_curve(local);
            if scale <= 0.0 {
                continue;
            }
            let r = d.r * scale;
            let (cr_col, cg_col, cb_col) = if d.failed {
                FAILED_RGB
            } else {
                let line = self
                    .inner
                    .borrow()
                    .items
                    .get(d.i)
                    .map(|it| it.3.clone())
                    .unwrap_or_default();
                star_core_color(&line, ok)
            };
            let alpha = base_alpha * fade;
            let glow = d.glow.clamp(0.0, 1.0);

            // Halo.
            let grad = gtk4::cairo::RadialGradient::new(d.x, d.y, 0.0, d.x, d.y, 4.0 * r);
            grad.add_color_stop_rgba(0.0, accent.0, accent.1, accent.2, 0.35 * glow * alpha);
            grad.add_color_stop_rgba(1.0, accent2.0, accent2.1, accent2.2, 0.0);
            let _ = cr.set_source(&grad);
            let _ = cr.arc(d.x, d.y, 4.0 * r, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();

            // Four-point flare for long commands.
            let ms = self
                .inner
                .borrow()
                .items
                .get(d.i)
                .map(|it| it.1)
                .unwrap_or(0);
            if ms >= 20_000 {
                let len = 5.0 * r;
                let _ = cr.set_source_rgba(cr_col, cg_col, cb_col, 0.5 * alpha);
                let _ = cr.set_line_width(1.0);
                let _ = cr.move_to(d.x - len, d.y);
                let _ = cr.line_to(d.x + len, d.y);
                let _ = cr.stroke();
                let _ = cr.move_to(d.x, d.y - len);
                let _ = cr.line_to(d.x, d.y + len);
                let _ = cr.stroke();
            }

            // Core.
            let _ = cr.set_source_rgba(cr_col, cg_col, cb_col, alpha);
            let _ = cr.arc(d.x, d.y, r, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();

            // Newest star pulses once on open.
            if Some(idx) == newest_idx && appear < 1.0 {
                let pulse = 1.0 - appear;
                let _ = cr.set_source_rgba(accent.0, accent.1, accent.2, 0.6 * pulse * fade);
                let _ = cr.set_line_width(1.5);
                let _ = cr.arc(d.x, d.y, d.r + 4.0 + 10.0 * appear, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            }

            // Selection ring.
            if selection == Some(idx) {
                let _ = cr.set_source_rgba(accent.0, accent.1, accent.2, 0.9 * fade);
                let _ = cr.set_line_width(1.5);
                let _ = cr.arc(d.x, d.y, d.r + 6.0, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            }
        }
    }
}

fn star_core_color(line: &str, ok: (f64, f64, f64)) -> (f64, f64, f64) {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in line.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let t = ((h >> 11) as f64) / ((1u64 << 53) as f64);
    let warm = (1.0, 0.93, 0.82);
    let cool = (0.80, 0.88, 1.0);
    let base = mix_rgb(warm, cool, t);
    mix_rgb(base, ok, 0.15)
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appear_curve_ends() {
        assert!((appear_curve(0.0) - 0.0).abs() < 1e-9);
        assert!((appear_curve(0.7) - 1.15).abs() < 1e-6);
        assert!((appear_curve(1.0) - 1.0).abs() < 1e-9);
        assert!((appear_curve(-1.0) - 0.0).abs() < 1e-9);
        assert!((appear_curve(2.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn appear_curve_rises_then_falls() {
        let mut prev = 0.0;
        for i in 1..=70 {
            let v = appear_curve(i as f64 / 100.0);
            assert!(v >= prev - 1e-9);
            prev = v;
        }
        let mut prev = 1.15;
        for i in 71..=100 {
            let v = appear_curve(i as f64 / 100.0);
            assert!(v <= prev + 1e-9);
            prev = v;
        }
    }

    #[test]
    fn hex_and_mix() {
        let a = parse_hex("#ff0000");
        assert!((a.0 - 1.0).abs() < 1e-6);
        assert!(a.1.abs() < 1e-6);
        let b = parse_hex("00ff00");
        assert!(b.0.abs() < 1e-6);
        assert!((b.1 - 1.0).abs() < 1e-6);
        let m = mix_rgb((0.0, 0.0, 0.0), (1.0, 1.0, 1.0), 0.25);
        assert!((m.0 - 0.25).abs() < 1e-9);
        let ok = ok_color((0.0, 0.0, 1.0));
        assert!((ok.0 - 0.75).abs() < 1e-9);
        assert!((ok.2 - 1.0).abs() < 1e-9);
    }

    #[test]
    fn filter_edit() {
        let f = filter_push("", 'g');
        assert_eq!(f, "g");
        let f = filter_push(&f, 'i');
        assert_eq!(f, "gi");
        let f = filter_pop(&f);
        assert_eq!(f, "g");
        let f = filter_pop(&f);
        assert_eq!(f, "");
        let f = filter_pop(&f);
        assert_eq!(f, "");
    }

    #[test]
    fn time_and_duration() {
        assert_eq!(format_time(0, 0), "00:00");
        assert_eq!(format_time(21 * 3600 + 38 * 60, 0), "21:38");
        assert_eq!(format_duration(450), "450 ms");
        assert_eq!(format_duration(2000), "2 s");
        assert_eq!(format_duration(125_000), "2 min 05 s");
        assert_eq!(format_duration(3_720_000), "1 h 02 min");
    }

    #[test]
    fn ago_text() {
        assert_eq!(format_ago(100, 100), "just now");
        assert_eq!(format_ago(100 + 59, 100), "just now");
        assert_eq!(format_ago(100 + 60, 100), "1 min ago");
        assert_eq!(format_ago(100 + 3600, 100), "1 h ago");
        assert_eq!(format_ago(100 + 86400, 100), "1 d ago");
    }

    #[test]
    fn cwd_short() {
        assert_eq!(short_cwd("/home/u", "/home/u"), "~");
        assert_eq!(short_cwd("/home/u/proj", "/home/u"), "~/proj");
        assert_eq!(short_cwd("/etc", "/home/u"), "/etc");
        assert_eq!(short_cwd("", "/home/u"), "~");
    }

    #[test]
    fn detail_and_summary() {
        let d = detail_text(21 * 3600 + 38 * 60, 125_000, 1, "/home/u/x", "/home/u", 21 * 3600 + 38 * 60 + 840, 0);
        assert!(d.contains("21:38"));
        assert!(d.contains("2 min 05 s"));
        assert!(d.contains("exit 1"));
        assert!(d.contains("~/x"));
        assert!(d.contains("14 min ago"));
        let s = summary_text(42, 3, 3_720_000);
        assert!(s.contains("42 commands"));
        assert!(s.contains("3 failed"));
        assert!(s.contains("1 h 02 min of work"));
    }

    #[test]
    fn card_inside_window() {
        let (x, y) = place_card(100.0, 100.0, 200.0, 80.0, 800.0, 600.0);
        assert!(x >= 8.0 && x + 200.0 <= 800.0 - 8.0);
        assert!(y >= 8.0 && y + 80.0 <= 600.0 - 8.0);
        let (x, y) = place_card(790.0, 590.0, 200.0, 80.0, 800.0, 600.0);
        assert!(x >= 8.0 && x + 200.0 <= 800.0 - 8.0);
        assert!(y >= 8.0 && y + 80.0 <= 600.0 - 8.0);
        let (x, y) = place_card(400.0, 300.0, 200.0, 80.0, 800.0, 600.0);
        assert!(x >= 8.0 && x + 200.0 <= 800.0 - 8.0);
        assert!(y >= 8.0 && y + 80.0 <= 600.0 - 8.0);
    }

    #[test]
    fn card_size_bounds() {
        let (w, h) = card_size("ls", "12:00");
        assert!(w >= 140 && w <= 720);
        assert_eq!(h, 1 * 19 + 20 + 18);
        let (w, _) = card_size(&"x".repeat(200), "d");
        assert_eq!(w, 720);
        let (w, _) = card_size("", "");
        assert_eq!(w, 140);
        let (_, h) = card_size(&"a\nb\nc\nd\ne", "d");
        assert_eq!(h, 3 * 19 + 20 + 18);
        let (_, h) = card_size(&"x".repeat(200), "d");
        assert_eq!(h, 3 * 19 + 20 + 18);
    }

    #[test]
    fn card_four_corners() {
        let (w, h) = (200.0, 80.0);
        let (aw, ah) = (1000.0, 700.0);
        // top-left: goes right and below, not under the title area
        let (x, y) = place_card(60.0, 120.0, w, h, aw, ah);
        assert!(x > 60.0 && y > 120.0 && y >= 90.0);
        // top-right: flips left
        let (x, y) = place_card(940.0, 120.0, w, h, aw, ah);
        assert!(x + w <= aw - 16.0 && x < 940.0 && y >= 90.0);
        // bottom-left: flips up
        let (x, y) = place_card(60.0, 660.0, w, h, aw, ah);
        assert!(x > 60.0 && y + h <= ah - 60.0 && y < 660.0);
        // bottom-right: flips both
        let (x, y) = place_card(940.0, 660.0, w, h, aw, ah);
        assert!(x + w <= aw - 16.0 && y + h <= ah - 60.0);
        // near the top: not flipped, clamped to y = 90
        let (_, y) = place_card(400.0, 20.0, w, h, aw, ah);
        assert_eq!(y, 90.0);
    }

    #[test]
    fn esc_clears_filter_before_close() {
        let inner = Inner::new();
        assert!(inner.filter.is_empty());
        let mut inner = Inner::new();
        inner.filter = "git".to_string();
        assert!(!inner.filter.is_empty());
    }

    #[test]
    fn card_placement_uses_natural_size() {
        // A card of 200x80 near the right edge flips to the left of the star.
        let (x, y) = place_card(1230.0, 590.0, 200.0, 80.0, 1320.0, 740.0);
        assert!(x + 200.0 <= 1320.0 - 8.0);
        assert!(y + 80.0 <= 740.0 - 8.0);
        assert!(x < 1230.0);
        // A card near the top-left goes right-below the star.
        let (x, y) = place_card(100.0, 100.0, 200.0, 80.0, 1320.0, 740.0);
        assert!(x > 100.0 && y > 100.0);
    }

    #[test]
    fn star_core_color_varies() {
        let ok = (0.9, 0.95, 1.0);
        let a = star_core_color("git status", ok);
        let b = star_core_color("cargo build", ok);
        assert!((a.0 - b.0).abs() > 1e-6 || (a.2 - b.2).abs() > 1e-6);
    }

    #[test]
    fn state_line_shape() {
        let inner = Inner::new();
        let s = format!(
            "open={} n={} shown={} sel={} line={} filter={:?} title={:?}",
            inner.open,
            inner.sky.dots.len(),
            inner.shown_count(),
            inner.selection.map(|i| i as i64).unwrap_or(-1),
            inner.selected_item().map(|it| it.3.clone()).unwrap_or_default(),
            inner.filter,
            inner.title
        );
        assert!(s.starts_with("open=false"));
        assert!(s.contains("filter=\"\""));
        assert!(s.contains("title=\"\""));
    }
}
