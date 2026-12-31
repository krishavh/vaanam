//! HUD side panel: clock, system gauges, top processes and session info.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};

use gtk4::cairo;
use gtk4::gdk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::prelude::*;

use crate::a11y;
use crate::sysinfo::{self, Sampler, Snapshot};
use crate::themes::{self, Theme};

const HIST: usize = 60;
const PANEL_W: i32 = 264;
const MARGIN: i32 = 20;
const CONTENT_W: i32 = PANEL_W - 2 * MARGIN;
const CORES_W: i32 = CONTENT_W - 64 - 12;
const TOP_ROW_H: i32 = 22;


const UI_FONT: &str = "\"Ubuntu\", \"SF Pro Text\", \"Helvetica Neue\", sans-serif";
const MONO_FONT: &str = "\"Ubuntu Mono\", \"Menlo\", monospace";

// -- pure helpers ----------------------------------------------------------

fn hex_rgba(hex: &str, alpha: f32) -> String {
    let c = themes::hex_rgb(hex);
    let r = (c[0] * 255.0).round() as i32;
    let g = (c[1] * 255.0).round() as i32;
    let b = (c[2] * 255.0).round() as i32;
    format!("rgba({},{},{},{})", r, g, b, alpha)
}

fn fmt_pct(v: f32) -> String {
    let n = v.round() as i32;
    format!("{}%", n)
}

pub(crate) fn short_path(path: &str, home: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut p = path.to_string();
    if !home.is_empty() {
        if p == home {
            p = "~".to_string();
        } else if p.starts_with(home) && p.as_bytes().get(home.len()) == Some(&b'/') {
            p = format!("~{}", &p[home.len()..]);
        }
    }
    let chars: Vec<char> = p.chars().collect();
    if chars.len() <= max_chars {
        return p;
    }
    let keep = max_chars.saturating_sub(1);
    let left = keep / 2;
    let right = keep - left;
    let mut out = String::new();
    for c in &chars[..left] {
        out.push(*c);
    }
    out.push('\u{2026}');
    for c in &chars[chars.len() - right..] {
        out.push(*c);
    }
    out
}

fn spark_points(values: &[f32], w: f64, h: f64, max: f32) -> Vec<(f64, f64)> {
    let n = values.len();
    if n < 2 || w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    let smax = if max > 0.0 { max } else { 1.0 };
    let step = w / (n - 1) as f64;
    let mut out = Vec::with_capacity(n);
    for (i, v) in values.iter().enumerate() {
        let mut v = *v;
        if v != v {
            v = 0.0;
        }
        let norm = (v / smax).clamp(0.0, 1.0) as f64;
        out.push((i as f64 * step, h - norm * h));
    }
    out
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 3.0 * pi / 2.0);
    cr.close_path();
}

/// Glass plate rectangle around the HUD panel, in logical pixels from the top left of the
/// window: starts 14 px left of the panel, 10 px from the top, ends 10 px from the right and
/// bottom edges of the window. Returns (x, y, width, height).
fn plate(panel_x: f64, win_w: f64, win_h: f64) -> Option<[f32; 4]> {
    if win_w <= 0.0 || win_h <= 0.0 {
        return None;
    }
    let x0 = panel_x - 14.0;
    let y0 = 10.0;
    let x1 = win_w - 10.0;
    let y1 = win_h - 10.0;
    let w = x1 - x0;
    let h = y1 - y0;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    Some([x0 as f32, y0 as f32, w as f32, h as f32])
}

/// A value that changes while the panel is open. An `Inscription` is drawn again but never asks for a new
/// layout; a `Label` does, and on macOS each layout of a window works out the size of the window again, so
/// the whole window jerked once a second.
fn value(class: &str, text: &str, xalign: f32) -> gtk4::Inscription {
    let v = gtk4::Inscription::new(Some(text));
    v.add_css_class(class);
    v.set_xalign(xalign);
    v.set_text_overflow(gtk4::InscriptionOverflow::EllipsizeEnd);
    v.set_min_lines(1);
    v
}

fn set_value(v: &gtk4::Inscription, text: &str) {
    if v.text().as_deref() != Some(text) {
        v.set_text(Some(text));
    }
}

fn set_text_if_changed(label: &gtk4::Label, text: &str) {
    if label.text().as_str() != text {
        label.set_text(text);
    }
}

fn ring_markup(pct: f32) -> String {
    let n = pct.round() as i32;
    format!("{}<span size=\"70%\" alpha=\"60%\">%</span>", n)
}

/// Runs `draw` on an ARGB32 image surface of (w*scale) x (h*scale) pixels with the context
/// scaled by `scale`, and returns a paintable whose own size is w x h (logical pixels).
fn render_paintable(
    w: i32,
    h: i32,
    scale: i32,
    draw: impl FnOnce(&cairo::Context, i32, i32),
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
        draw(&cr, w, h);
    }
    surface.flush();
    let stride = surface.stride();
    let data = surface.data().ok()?;
    let bytes = glib::Bytes::from(&data[..]);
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

// -- drawing ---------------------------------------------------------------

fn draw_ring(cr: &cairo::Context, w: i32, h: i32, cpu: f32, accent: [f32; 3], fg: [f32; 3]) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    let r = (w.min(h) as f64) / 2.0 - 4.0;
    if r <= 0.0 {
        return;
    }
    let pi = std::f64::consts::PI;
    cr.set_line_width(5.0);
    cr.set_line_cap(cairo::LineCap::Round);
    let _ = cr.set_source_rgba(fg[0] as f64, fg[1] as f64, fg[2] as f64, 0.12);
    cr.new_sub_path();
    cr.arc(cx, cy, r, 0.0, 2.0 * pi);
    let _ = cr.stroke();

    let frac = cpu.clamp(0.0, 1.0) as f64;
    if frac > 0.001 {
        let a0 = -pi / 2.0;
        let a1 = a0 + 2.0 * pi * frac;
        let _ = cr.set_source_rgba(accent[0] as f64, accent[1] as f64, accent[2] as f64, 0.95);
        cr.new_sub_path();
        cr.arc(cx, cy, r, a0, a1);
        let _ = cr.stroke();
    }
}

fn draw_cores(cr: &cairo::Context, w: i32, h: i32, cores: &[f32], accent: [f32; 3], fg: [f32; 3]) {
    let bar_w = 8.0;
    let gap = 5.0;
    let max_bars = (((w as f64 + gap) / (bar_w + gap)).floor() as usize).min(16);
    let n = cores.len().min(max_bars);
    if n == 0 {
        return;
    }
    let hh = h as f64;
    for i in 0..n {
        let v = cores[i].clamp(0.0, 1.0) as f64;
        let x = i as f64 * (bar_w + gap);
        rounded_rect(cr, x, 0.0, bar_w, hh, 3.0);
        let _ = cr.set_source_rgba(fg[0] as f64, fg[1] as f64, fg[2] as f64, 0.10);
        let _ = cr.fill();
        let fh = hh * v;
        if fh > 1.0 {
            rounded_rect(cr, x, hh - fh, bar_w, fh, 3.0);
            let _ = cr.set_source_rgba(
                accent[0] as f64,
                accent[1] as f64,
                accent[2] as f64,
                0.35 + 0.65 * v,
            );
            let _ = cr.fill();
        }
    }
}

fn spark_path(cr: &cairo::Context, pts: &[(f64, f64)]) {
    cr.move_to(pts[0].0, pts[0].1);
    for i in 1..pts.len() {
        let (px, py) = pts[i - 1];
        let (cx, cy) = pts[i];
        let mx = (px + cx) / 2.0;
        cr.curve_to(mx, py, mx, cy, cx, cy);
    }
}

fn draw_spark(
    cr: &cairo::Context,
    w: i32,
    h: i32,
    hist: &[f32],
    max: f32,
    color: [f32; 3],
    alpha: f64,
    fill: bool,
) {
    let pts = spark_points(hist, w as f64, h as f64, max);
    if pts.len() < 2 {
        return;
    }
    cr.set_line_width(1.5);
    cr.set_line_join(cairo::LineJoin::Round);
    let _ = cr.set_source_rgba(color[0] as f64, color[1] as f64, color[2] as f64, alpha);
    spark_path(cr, &pts);
    let _ = cr.stroke();
    if fill {
        spark_path(cr, &pts);
        cr.line_to(pts[pts.len() - 1].0, h as f64);
        cr.line_to(pts[0].0, h as f64);
        cr.close_path();
        let grad = cairo::LinearGradient::new(0.0, 0.0, 0.0, h as f64);
        grad.add_color_stop_rgba(
            0.0,
            color[0] as f64,
            color[1] as f64,
            color[2] as f64,
            0.28 * alpha,
        );
        grad.add_color_stop_rgba(1.0, color[0] as f64, color[1] as f64, color[2] as f64, 0.0);
        let _ = cr.set_source(&grad);
        let _ = cr.fill();
    }
}

fn draw_bar(cr: &cairo::Context, w: i32, h: i32, frac: f32, accent: [f32; 3], fg: [f32; 3]) {
    let frac = frac.clamp(0.0, 1.0) as f64;
    let ww = w as f64;
    let hh = h as f64;
    rounded_rect(cr, 0.0, 0.0, ww, hh, hh / 2.0);
    let _ = cr.set_source_rgba(fg[0] as f64, fg[1] as f64, fg[2] as f64, 0.10);
    let _ = cr.fill();
    let fw = ww * frac;
    if fw > 0.5 {
        rounded_rect(cr, 0.0, 0.0, fw.max(hh), hh, hh / 2.0);
        let _ = cr.set_source_rgba(accent[0] as f64, accent[1] as f64, accent[2] as f64, 0.95);
        let _ = cr.fill();
    }
}

// -- CSS -------------------------------------------------------------------

fn build_css(theme: &Theme) -> String {
    let fg = hex_rgba(theme.fg, 1.0);
    let fg70 = hex_rgba(theme.fg, 0.70);
    let fg65 = hex_rgba(theme.fg, 0.65);
    let fg55 = hex_rgba(theme.fg, 0.55);
    let fg50 = hex_rgba(theme.fg, 0.50);
    let accent = hex_rgba(theme.accent, 1.0);
    let accent75 = hex_rgba(theme.accent, 0.75);
    format!(
        ".vhud-root {{ background: transparent; }}\n\
.vhud-clock {{ font-family: {ui}; font-weight: 200; font-size: 34pt; color: {fg}; }}\n\
.vhud-sec {{ font-family: {ui}; font-size: 12pt; color: {accent}; }}\n\
.vhud-date {{ font-family: {ui}; font-size: 10.5pt; color: {fg70}; }}\n\
.vhud-section {{ font-family: {ui}; font-size: 8.5pt; letter-spacing: 2.5px; color: {accent75}; }}\n\
.vhud-ring-num {{ font-family: {mono}; font-size: 13pt; color: {fg}; }}\n\
.vhud-info {{ font-family: {ui}; font-size: 9.5pt; color: {fg55}; }}\n\
.vhud-key {{ font-family: {ui}; font-size: 9.5pt; color: {fg55}; }}\n\
.vhud-val {{ font-family: {mono}; font-size: 9.5pt; color: {fg70}; }}\n\
.vhud-arrow {{ font-family: {ui}; font-size: 9.5pt; color: {accent}; }}\n\
.vhud-net {{ font-family: {mono}; font-size: 9.5pt; color: {fg70}; }}\n\
.vhud-top-name {{ font-family: {ui}; font-size: 9.5pt; color: {fg70}; }}\n\
.vhud-top-pct {{ font-family: {mono}; font-size: 9.5pt; color: {fg70}; }}\n\
.vhud-foot {{ font-family: {ui}; font-size: 9pt; color: {fg70}; }}\n\
.vhud-foot-right {{ font-family: {ui}; font-size: 9pt; color: {fg70}; }}\n\
.vhud-here-branch {{ font-family: {mono}; font-size: 14px; color: {fg}; }}\n\
.vhud-here-up {{ font-family: {mono}; font-size: 10px; color: {accent}; }}\n\
.vhud-here-down {{ font-family: {mono}; font-size: 10px; color: #ffd08a; }}\n\
.vhud-here-words {{ font-family: {ui}; font-size: 12px; color: {fg65}; }}\n\
.vhud-here-words-red {{ font-family: {ui}; font-size: 12px; color: #ff6b7f; }}\n\
.vhud-here-last {{ font-family: {ui}; font-size: 12px; color: {fg50}; }}\n\
.vhud-scroll scrollbar {{ opacity: 0; min-width: 0; min-height: 0; }}\n\
.vhud-scroll scrollbar slider {{ min-width: 0; min-height: 0; }}\n",
        ui = UI_FONT,
        mono = MONO_FONT,
        fg = fg,
        fg70 = fg70,
        fg65 = fg65,
        fg55 = fg55,
        fg50 = fg50,
        accent = accent,
        accent75 = accent75,
    )
}

// -- top process row -------------------------------------------------------

struct TopRow {
    row: gtk4::Box,
    name: gtk4::Inscription,
    pct: gtk4::Inscription,
    bar: gtk4::Picture,
    frac: Rc<Cell<f32>>,
}

// -- Hud -------------------------------------------------------------------

pub struct Hud {
    outer: gtk4::ScrolledWindow,
    root: gtk4::Box,
    provider: gtk4::CssProvider,
    theme: Cell<&'static Theme>,
    accent: Rc<Cell<[f32; 3]>>,
    fg: Rc<Cell<[f32; 3]>>,

    clock: gtk4::Label,
    sec: gtk4::Inscription,
    date: gtk4::Label,
    ring_num: gtk4::Inscription,
    info: gtk4::Inscription,
    mem_val: gtk4::Inscription,
    disk_val: gtk4::Inscription,
    rx_val: gtk4::Inscription,
    tx_val: gtk4::Inscription,
    slot: gtk4::Box,
    foot_left: gtk4::Label,
    foot_right: gtk4::Label,

    ring_area: gtk4::Picture,
    cores_area: gtk4::Picture,
    cpu_spark: gtk4::Picture,
    mem_bar: gtk4::Picture,
    disk_bar: gtk4::Picture,
    net_spark: gtk4::Picture,
    top_rows: Vec<TopRow>,

    cpu: Rc<Cell<f32>>,
    cores: Rc<RefCell<Vec<f32>>>,
    cpu_hist: Rc<RefCell<VecDeque<f32>>>,
    rx_hist: Rc<RefCell<VecDeque<f32>>>,
    tx_hist: Rc<RefCell<VecDeque<f32>>>,
    mem_frac: Rc<Cell<f32>>,
    disk_frac: Rc<Cell<f32>>,
    renders: Cell<u64>,

    sampler: RefCell<Option<Sampler>>,
    timer: Cell<Option<glib::SourceId>>,
    shown: Cell<bool>,
    cwd: RefCell<Option<String>>,
    self_weak: Weak<Hud>,
}

impl Hud {
    pub fn new(theme: &'static Theme) -> Rc<Hud> {
        let provider = gtk4::CssProvider::new();
        let css = build_css(theme);
        crate::omarchy::style(&provider, &css);
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }

        let accent = Rc::new(Cell::new(themes::hex_rgb(theme.accent)));
        let fg = Rc::new(Cell::new(themes::hex_rgb(theme.fg)));

        let cpu = Rc::new(Cell::new(0.0f32));
        let cores = Rc::new(RefCell::new(Vec::<f32>::new()));
        let cpu_hist = Rc::new(RefCell::new(VecDeque::<f32>::new()));
        let rx_hist = Rc::new(RefCell::new(VecDeque::<f32>::new()));
        let tx_hist = Rc::new(RefCell::new(VecDeque::<f32>::new()));
        let mem_frac = Rc::new(Cell::new(0.0f32));
        let disk_frac = Rc::new(Cell::new(0.0f32));

        // root
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_size_request(PANEL_W, -1);
        root.set_hexpand(false);
        root.set_halign(gtk4::Align::End);
        root.set_margin_top(28);
        root.set_margin_bottom(MARGIN);
        root.set_margin_start(MARGIN);
        root.set_margin_end(MARGIN);
        root.set_vexpand(true);
        root.set_valign(gtk4::Align::Fill);
        root.add_css_class("vhud-root");

        // clock row
        let clock_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let clock = gtk4::Label::new(Some("--:--"));
        clock.add_css_class("vhud-clock");
        clock.set_valign(gtk4::Align::End);
        let sec = value("vhud-sec", "--", 0.0);
        sec.set_min_chars(3);
        sec.set_valign(gtk4::Align::End);
        sec.set_margin_bottom(10);
        clock_row.append(&clock);
        clock_row.append(&sec);
        root.append(&clock_row);

        // date
        let date = gtk4::Label::new(Some(""));
        date.add_css_class("vhud-date");
        date.set_halign(gtk4::Align::Start);
        date.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        date.set_max_width_chars(24);
        root.append(&date);

        // SYSTEM section
        let sys_section = gtk4::Label::new(Some("SYSTEM"));
        sys_section.add_css_class("vhud-section");
        sys_section.set_halign(gtk4::Align::Start);
        sys_section.set_margin_top(22);
        sys_section.set_margin_bottom(10);
        root.append(&sys_section);

        // system row: ring + cores
        let sys_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        let ring_overlay = gtk4::Overlay::new();
        let ring_area = gtk4::Picture::new();
        ring_area.set_can_shrink(false);
        ring_area.set_content_fit(gtk4::ContentFit::Fill);
        ring_area.set_size_request(64, 64);
        ring_area.set_hexpand(false);
        ring_area.set_halign(gtk4::Align::Start);
        ring_area.set_valign(gtk4::Align::Center);
        let ring_num = value("vhud-ring-num", "0%", 0.5);
        ring_num.set_size_request(64, -1);
        ring_num.set_valign(gtk4::Align::Center);
        ring_num.set_markup(Some(&ring_markup(0.0)));
        a11y::name(&ring_num, "Processor 0 percent");
        ring_overlay.set_child(Some(&ring_area));
        ring_overlay.add_overlay(&ring_num);
        sys_row.append(&ring_overlay);

        let right_col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        right_col.set_hexpand(true);
        let cores_area = gtk4::Picture::new();
        cores_area.set_can_shrink(false);
        cores_area.set_content_fit(gtk4::ContentFit::Fill);
        cores_area.set_size_request(CORES_W, 44);
        cores_area.set_hexpand(false);
        cores_area.set_valign(gtk4::Align::Center);
        let info = value("vhud-info", "load 0.00", 0.0);
        right_col.append(&cores_area);
        right_col.append(&info);
        sys_row.append(&right_col);
        root.append(&sys_row);

        // CPU sparkline
        let cpu_spark = gtk4::Picture::new();
        cpu_spark.set_can_shrink(false);
        cpu_spark.set_content_fit(gtk4::ContentFit::Fill);
        cpu_spark.set_size_request(CONTENT_W, 28);
        cpu_spark.set_hexpand(false);
        cpu_spark.set_margin_top(10);
        cpu_spark.set_margin_bottom(10);
        root.append(&cpu_spark);

        // Memory row
        let mem_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        let mem_key = gtk4::Label::new(Some("Memory"));
        mem_key.add_css_class("vhud-key");
        mem_key.set_halign(gtk4::Align::Start);
        let mem_val = value("vhud-val", "0 B / 0 B", 1.0);
        mem_val.set_hexpand(true);
        mem_row.append(&mem_key);
        mem_row.append(&mem_val);
        root.append(&mem_row);
        let mem_bar = gtk4::Picture::new();
        mem_bar.set_can_shrink(false);
        mem_bar.set_content_fit(gtk4::ContentFit::Fill);
        mem_bar.set_size_request(CONTENT_W, 4);
        mem_bar.set_hexpand(false);
        mem_bar.set_margin_top(4);
        mem_bar.set_margin_bottom(14);
        root.append(&mem_bar);

        // Disk row
        let disk_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        let disk_key = gtk4::Label::new(Some("Disk"));
        disk_key.add_css_class("vhud-key");
        disk_key.set_halign(gtk4::Align::Start);
        let disk_val = value("vhud-val", "0 B / 0 B", 1.0);
        disk_val.set_hexpand(true);
        disk_row.append(&disk_key);
        disk_row.append(&disk_val);
        root.append(&disk_row);
        let disk_bar = gtk4::Picture::new();
        disk_bar.set_can_shrink(false);
        disk_bar.set_content_fit(gtk4::ContentFit::Fill);
        disk_bar.set_size_request(CONTENT_W, 4);
        disk_bar.set_hexpand(false);
        disk_bar.set_margin_top(4);
        disk_bar.set_margin_bottom(10);
        root.append(&disk_bar);

        // Network rates
        let rx_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        let rx_arrow = gtk4::Label::new(Some("\u{2193}"));
        rx_arrow.add_css_class("vhud-arrow");
        a11y::name(&rx_arrow, "Download");
        let rx_val = value("vhud-net", "0 B/s", 0.0);
        rx_val.set_hexpand(true);
        rx_row.append(&rx_arrow);
        rx_row.append(&rx_val);
        root.append(&rx_row);

        let tx_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
        let tx_arrow = gtk4::Label::new(Some("\u{2191}"));
        tx_arrow.add_css_class("vhud-arrow");
        a11y::name(&tx_arrow, "Upload");
        let tx_val = value("vhud-net", "0 B/s", 0.0);
        tx_val.set_hexpand(true);
        tx_row.append(&tx_arrow);
        tx_row.append(&tx_val);
        root.append(&tx_row);

        // Network sparkline
        let net_spark = gtk4::Picture::new();
        net_spark.set_can_shrink(false);
        net_spark.set_content_fit(gtk4::ContentFit::Fill);
        net_spark.set_size_request(CONTENT_W, 44);
        net_spark.set_hexpand(false);
        net_spark.set_margin_top(6);
        net_spark.set_margin_bottom(10);
        root.append(&net_spark);

        // TOP section
        let top_section = gtk4::Label::new(Some("TOP"));
        top_section.add_css_class("vhud-section");
        top_section.set_halign(gtk4::Align::Start);
        top_section.set_margin_top(22);
        top_section.set_margin_bottom(10);
        root.append(&top_section);

        // top rows
        let mut top_rows = Vec::new();
        for _ in 0..4 {
            let row = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
            row.set_size_request(-1, TOP_ROW_H);
            let hrow = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
            let name = value("vhud-top-name", "", 0.0);
            name.set_hexpand(true);
            let pct = value("vhud-top-pct", "", 1.0);
            pct.set_min_chars(7);
            hrow.append(&name);
            hrow.append(&pct);
            row.append(&hrow);
            let bar = gtk4::Picture::new();
            bar.set_can_shrink(false);
            bar.set_content_fit(gtk4::ContentFit::Fill);
            bar.set_size_request(CONTENT_W, 2);
            bar.set_hexpand(false);
            row.append(&bar);
            // An empty row keeps its place: rows that come and go moved everything below them, each second.
            row.set_opacity(0.0);
            root.append(&row);
            top_rows.push(TopRow {
                row,
                name,
                pct,
                bar,
                frac: Rc::new(Cell::new(0.0f32)),
            });
        }

        // spacer
        let spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        spacer.set_vexpand(true);
        root.append(&spacer);

        // the kolam of the day (kolamglue.rs fills it)
        let slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        slot.set_halign(gtk4::Align::Center);
        slot.set_margin_bottom(8);
        root.append(&slot);

        // footer
        let foot_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        foot_row.set_margin_bottom(16);
        let foot_left = gtk4::Label::new(Some("\u{25b8} ~"));
        foot_left.add_css_class("vhud-foot");
        foot_left.set_halign(gtk4::Align::Start);
        foot_left.set_hexpand(true);
        foot_left.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        foot_left.set_max_width_chars(18);
        let foot_right = gtk4::Label::new(Some(""));
        foot_right.add_css_class("vhud-foot-right");
        foot_right.set_halign(gtk4::Align::End);
        foot_right.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        foot_right.set_max_width_chars(14);
        foot_row.append(&foot_left);
        foot_row.append(&foot_right);
        root.append(&foot_row);

        let outer = gtk4::ScrolledWindow::new();
        // It scrolls in a low window, but without a bar: a bar that comes makes the panel wider and the text narrower.
        // External also sideways, with a fixed width: no text of any length or font moves the terminal beside it.
        outer.set_policy(gtk4::PolicyType::External, gtk4::PolicyType::External);
        outer.set_propagate_natural_width(false);
        outer.set_size_request(PANEL_W + 2 * MARGIN, -1);
        outer.set_child(Some(&root));
        outer.add_css_class("vhud-scroll");
        outer.set_hexpand(false);
        outer.set_halign(gtk4::Align::End);
        outer.set_vexpand(true);
        outer.set_valign(gtk4::Align::Fill);
        outer.set_visible(false); // set_shown(true) shows it
        outer.set_focusable(true);
        a11y::role(&outer, gtk4::AccessibleRole::Region);
        a11y::name(&outer, "Side panel");
        a11y::note(
            &outer,
            "System, memory, disk, network and the busiest programs",
        );
        for pic in [
            &ring_area,
            &cores_area,
            &cpu_spark,
            &mem_bar,
            &disk_bar,
            &net_spark,
        ] {
            a11y::silent(pic);
        }
        for row in &top_rows {
            a11y::silent(&row.bar);
        }

        let hud = Rc::new_cyclic(|weak| Hud {
            outer,
            root,
            provider,
            theme: Cell::new(theme),
            accent,
            fg,
            clock,
            sec,
            date,
            ring_num,
            info,
            mem_val,
            disk_val,
            rx_val,
            tx_val,
            slot,
            foot_left,
            foot_right,
            ring_area,
            cores_area,
            cpu_spark,
            mem_bar,
            disk_bar,
            net_spark,
            top_rows,
            cpu,
            cores,
            cpu_hist,
            rx_hist,
            tx_hist,
            mem_frac,
            disk_frac,
            renders: Cell::new(0),
            sampler: RefCell::new(None),
            timer: Cell::new(None),
            shown: Cell::new(false),
            cwd: RefCell::new(None),
            self_weak: weak.clone(),
        });
        {
            let weak = Rc::downgrade(&hud);
            hud.root.connect_scale_factor_notify(move |_| {
 crate::crash::guard("scale_factor_notify", || {
                if let Some(hud) = weak.upgrade() {
                    hud.render_all();
                }
            });
});
        }
        hud
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.outer.clone().upcast()
    }

    fn render_into(
        &self,
        pic: &gtk4::Picture,
        w: i32,
        h: i32,
        draw: impl FnOnce(&cairo::Context, i32, i32),
    ) {
        if !self.shown.get() {
            return;
        }
        let scale = self.root.scale_factor().max(1);
        if let Some(p) = render_paintable(w, h, scale, draw) {
            pic.set_paintable(Some(&p));
            self.renders.set(self.renders.get() + 1);
        }
    }

    fn render_ring(&self) {
        let cpu = self.cpu.get();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&self.ring_area, 64, 64, move |cr, w, h| {
            draw_ring(cr, w, h, cpu, accent, fg);
        });
    }

    fn render_cores(&self) {
        let vals: Vec<f32> = self.cores.borrow().clone();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&self.cores_area, CORES_W, 44, move |cr, w, h| {
            draw_cores(cr, w, h, &vals, accent, fg);
        });
    }

    fn render_cpu_spark(&self) {
        let vals: Vec<f32> = self.cpu_hist.borrow().iter().copied().collect();
        let accent = self.accent.get();
        self.render_into(&self.cpu_spark, CONTENT_W, 28, move |cr, w, h| {
            draw_spark(cr, w, h, &vals, 1.0, accent, 1.0, true);
        });
    }

    fn render_mem_bar(&self) {
        let frac = self.mem_frac.get();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&self.mem_bar, CONTENT_W, 4, move |cr, w, h| {
            draw_bar(cr, w, h, frac, accent, fg);
        });
    }

    fn render_disk_bar(&self) {
        let frac = self.disk_frac.get();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&self.disk_bar, CONTENT_W, 4, move |cr, w, h| {
            draw_bar(cr, w, h, frac, accent, fg);
        });
    }

    fn render_net_spark(&self) {
        let rx: Vec<f32> = self.rx_hist.borrow().iter().copied().collect();
        let tx: Vec<f32> = self.tx_hist.borrow().iter().copied().collect();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&self.net_spark, CONTENT_W, 44, move |cr, w, h| {
            let mut smax = 10240.0f32;
            for v in rx.iter().chain(tx.iter()) {
                if *v > smax {
                    smax = *v;
                }
            }
            draw_spark(cr, w, h, &rx, smax, accent, 1.0, false);
            draw_spark(cr, w, h, &tx, smax, fg, 0.55, false);
        });
    }

    fn render_top_row(&self, row: &TopRow) {
        let frac = row.frac.get();
        let accent = self.accent.get();
        let fg = self.fg.get();
        self.render_into(&row.bar, CONTENT_W, 2, move |cr, w, h| {
            draw_bar(cr, w, h, frac, accent, fg);
        });
    }

    fn render_all(&self) {
        if !self.shown.get() {
            return;
        }
        self.render_ring();
        self.render_cores();
        self.render_cpu_spark();
        self.render_mem_bar();
        self.render_disk_bar();
        self.render_net_spark();
        for row in &self.top_rows {
            self.render_top_row(row);
        }
    }

    pub fn set_theme(&self, theme: &'static Theme) {
        self.theme.set(theme);
        self.accent.set(themes::hex_rgb(theme.accent));
        self.fg.set(themes::hex_rgb(theme.fg));
        let css = build_css(theme);
        crate::omarchy::style(&self.provider, &css);
        self.render_all();
    }

    pub fn set_cwd(&self, cwd: Option<&str>) {
        let new = cwd.map(|s| s.to_string());
        if *self.cwd.borrow() == new {
            return;
        }
        *self.cwd.borrow_mut() = new;
        let home = std::env::var("HOME").unwrap_or_default();
        let path = self.cwd.borrow().clone().unwrap_or_else(|| "~".to_string());
        let short = short_path(&path, &home, 24);
        set_text_if_changed(&self.foot_left, &format!("\u{25b8} {}", short));
    }

    pub fn set_top_room(&self, px: i32) {
        let px = px.max(0);
        self.root.set_margin_top(28 + px);
    }

    pub fn panel_rect(&self, target: &impl IsA<gtk4::Widget>) -> Option<[f32; 4]> {
        if !self.shown.get() {
            return None;
        }
        let target = target.as_ref();
        let bounds = self.root.compute_bounds(target)?;
        let panel_x = bounds.x() as f64;
        let win_w = target.width() as f64;
        let win_h = target.height() as f64;
        plate(panel_x, win_w, win_h)
    }

    /// The free place above the footer.
    pub fn slot(&self) -> &gtk4::Box {
        &self.slot
    }

    pub fn set_shown(&self, shown: bool) {
        if shown == self.shown.get() {
            return;
        }
        self.shown.set(shown);
        self.outer.set_visible(shown);
        if shown {
            {
                let mut s = self.sampler.borrow_mut();
                if s.is_none() {
                    *s = Some(Sampler::start(1000));
                }
            }
            let weak = self.self_weak.clone();
            let id = crate::timers::timeout_add_seconds_local(1, move || match weak.upgrade() {
                Some(hud) => tick(&hud),
                None => glib::ControlFlow::Break,
            });
            self.timer.set(Some(id));
            self.render_all();
        } else {
            if let Some(id) = self.timer.take() {
                id.stop();
            }
            let mut s = self.sampler.borrow_mut();
            if let Some(sampler) = s.take() {
                sampler.stop();
            }
        }
    }

    /// The window is hidden: the sampler starts no programs until it is back.
    pub fn set_rest(&self, on: bool) {
        if let Some(s) = self.sampler.borrow().as_ref() {
            s.set_rest(on);
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    pub fn dump(&self) -> String {
        let seq = {
            let s = self.sampler.borrow();
            match s.as_ref() {
                Some(sampler) => sampler.latest().seq,
                None => 0,
            }
        };
        let cpu = (self.cpu.get() * 100.0).round() as i32;
        let mem = (self.mem_frac.get() * 100.0).round() as i32;
        let disk = (self.disk_frac.get() * 100.0).round() as i32;
        let cores = self.cores.borrow().len();
        let top = self.top_rows.iter().filter(|r| r.row.opacity() > 0.0).count();
        let place = self.slot.compute_bounds(&self.root).map_or(0.0, |b| b.y());
        let clock = self.clock.text().to_string();
        format!(
            "HUD shown={} seq={} cpu={} mem={} disk={} cores={} top={} clock={} renders={} place={}",
            self.shown.get(),
            seq,
            cpu,
            mem,
            disk,
            cores,
            top,
            clock,
            self.renders.get(),
            place
        )
    }
}

// -- timer tick ------------------------------------------------------------

fn tick(hud: &Rc<Hud>) -> glib::ControlFlow {
    // clock
    let now = glib::DateTime::now_local();
    let (hhmm, ss, date) = match now {
        Ok(dt) => {
            let hhmm = dt
                .format("%H:%M")
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "--:--".to_string());
            let ss = dt
                .format("%S")
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "--".to_string());
            let date = dt
                .format("%A %-d %B")
                .map(|s| s.to_string())
                .unwrap_or_else(|_| String::new());
            (hhmm, ss, date)
        }
        Err(_) => ("--:--".to_string(), "--".to_string(), String::new()),
    };
    set_text_if_changed(&hud.clock, &hhmm);
    set_value(&hud.sec, &ss);
    set_text_if_changed(&hud.date, &date);

    // sample
    let snap: Snapshot = {
        let s = hud.sampler.borrow();
        match s.as_ref() {
            Some(sampler) => sampler.latest(),
            None => return glib::ControlFlow::Continue,
        }
    };

    // cpu ring
    let cpu = (snap.cpu / 100.0).clamp(0.0, 1.0);
    if (cpu - hud.cpu.get()).abs() > 0.005 {
        hud.cpu.set(cpu);
        hud.render_ring();
        hud.ring_num.set_markup(Some(&ring_markup(cpu * 100.0)));
        a11y::name(
            &hud.ring_num,
            &format!("Processor {} percent", (cpu * 100.0).round() as i32),
        );
    }

    // cores
    let new_cores: Vec<f32> = snap
        .cores
        .iter()
        .map(|v| (v / 100.0).clamp(0.0, 1.0))
        .collect();
    let changed = {
        let old = hud.cores.borrow();
        old.len() != new_cores.len()
            || old
                .iter()
                .zip(new_cores.iter())
                .any(|(a, b)| (a - b).abs() > 0.01)
    };
    if changed {
        *hud.cores.borrow_mut() = new_cores;
        hud.render_cores();
    }

    // info
    let info = match snap.temp_c {
        Some(t) => format!("load {:.2} \u{00b7} {}\u{00b0}C", snap.load1, t.round() as i32),
        None => format!("load {:.2}", snap.load1),
    };
    set_value(&hud.info, &info);

    // cpu history
    {
        let mut h = hud.cpu_hist.borrow_mut();
        h.push_back(cpu);
        if h.len() > HIST {
            h.pop_front();
        }
    }
    hud.render_cpu_spark();

    // memory
    let mem_frac = if snap.mem_total > 0 {
        snap.mem_used as f32 / snap.mem_total as f32
    } else {
        0.0
    };
    if (mem_frac - hud.mem_frac.get()).abs() > 0.005 {
        hud.mem_frac.set(mem_frac);
        hud.render_mem_bar();
    }
    let mem_txt = format!(
        "{} / {}",
        sysinfo::human_bytes(snap.mem_used),
        sysinfo::human_bytes(snap.mem_total)
    );
    set_value(&hud.mem_val, &mem_txt);

    // disk
    let disk_frac = if snap.disk_total > 0 {
        snap.disk_used as f32 / snap.disk_total as f32
    } else {
        0.0
    };
    if (disk_frac - hud.disk_frac.get()).abs() > 0.005 {
        hud.disk_frac.set(disk_frac);
        hud.render_disk_bar();
    }
    let disk_txt = format!(
        "{} / {}",
        sysinfo::human_bytes(snap.disk_used),
        sysinfo::human_bytes(snap.disk_total)
    );
    set_value(&hud.disk_val, &disk_txt);

    // network
    let rx = snap.rx_bps as f32;
    let tx = snap.tx_bps as f32;
    {
        let mut h = hud.rx_hist.borrow_mut();
        h.push_back(rx);
        if h.len() > HIST {
            h.pop_front();
        }
    }
    {
        let mut h = hud.tx_hist.borrow_mut();
        h.push_back(tx);
        if h.len() > HIST {
            h.pop_front();
        }
    }
    hud.render_net_spark();
    set_value(&hud.rx_val, &sysinfo::human_rate(snap.rx_bps));
    set_value(&hud.tx_val, &sysinfo::human_rate(snap.tx_bps));

    // top processes
    for (i, row) in hud.top_rows.iter().enumerate() {
        if let Some((name, pct)) = snap.top.get(i) {
            row.row.set_opacity(1.0);
            set_value(&row.name, name);
            set_value(&row.pct, &fmt_pct(*pct));
            let frac = (*pct / 100.0).clamp(0.0, 1.0);
            if (frac - row.frac.get()).abs() > 0.005 {
                row.frac.set(frac);
                hud.render_top_row(row);
            }
        } else {
            row.row.set_opacity(0.0);
        }
    }

    // footer
    let home = std::env::var("HOME").unwrap_or_default();
    let cwd = hud.cwd.borrow().clone();
    let path = cwd.as_deref().unwrap_or("~");
    let short = short_path(path, &home, 24);
    set_text_if_changed(&hud.foot_left, &format!("\u{25b8} {}", short));

    let mut right = String::new();
    if let Some((pct, charging)) = snap.battery {
        if charging {
            right.push_str(&format!("\u{26a1} {}%  ", pct.round() as i32));
        } else {
            right.push_str(&format!("{}%  ", pct.round() as i32));
        }
    }
    right.push_str(&sysinfo::human_uptime(snap.uptime_s));
    set_text_if_changed(&hud.foot_right, &right);

    glib::ControlFlow::Continue
}

// -- tests -----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_path_home() {
        assert_eq!(short_path("/home/me", "/home/me", 24), "~");
        assert_eq!(short_path("/home/me/proj", "/home/me", 24), "~/proj");
        assert_eq!(short_path("/usr/bin", "/home/me", 24), "/usr/bin");
    }

    #[test]
    fn short_path_cut() {
        let p = "/very/long/path/that/exceeds/the/limit/here";
        let s = short_path(p, "", 24);
        assert_eq!(s.chars().count(), 24);
        assert!(s.contains('\u{2026}'));
    }

    #[test]
    fn fmt_pct_rounds() {
        assert_eq!(fmt_pct(10.0), "10%");
        assert_eq!(fmt_pct(9.6), "10%");
        assert_eq!(fmt_pct(0.0), "0%");
    }

    #[test]
    fn hex_rgba_format() {
        assert_eq!(hex_rgba("#5eead4", 0.75), "rgba(94,234,212,0.75)");
        assert_eq!(hex_rgba("#ffffff", 1.0), "rgba(255,255,255,1)");
    }

    #[test]
    fn spark_points_basic() {
        let vals = [0.0f32, 0.5, 1.0];
        let pts = spark_points(&vals, 100.0, 10.0, 1.0);
        assert_eq!(pts.len(), 3);
        assert!((pts[0].0 - 0.0).abs() < 1e-6);
        assert!((pts[0].1 - 10.0).abs() < 1e-6);
        assert!((pts[2].0 - 100.0).abs() < 1e-6);
        assert!((pts[2].1 - 0.0).abs() < 1e-6);
    }

    #[test]
    fn spark_points_empty() {
        let vals: [f32; 0] = [];
        assert!(spark_points(&vals, 100.0, 10.0, 1.0).is_empty());
    }

    #[test]
    fn ring_markup_small_percent() {
        assert_eq!(
            ring_markup(10.0),
            "10<span size=\"70%\" alpha=\"60%\">%</span>"
        );
        assert_eq!(
            ring_markup(7.4),
            "7<span size=\"70%\" alpha=\"60%\">%</span>"
        );
    }

    #[test]
    fn short_path_empty_and_boundary() {
        assert_eq!(short_path("", "/home/me", 24), "");
        assert_eq!(short_path("/home/me2/x", "/home/me", 24), "/home/me2/x");
        assert_eq!(short_path("/home/me/", "/home/me", 24), "~/");
        assert_eq!(short_path("/home/me", "/home/me", 24), "~");
        assert_eq!(short_path("/home/me/proj", "", 24), "/home/me/proj");
    }

    #[test]
    fn short_path_non_ascii_counts_chars() {
        let path = "/home/me/\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}/\u{1f600}/e\u{0301}";
        let home = "/home/me";
        let full = short_path(path, home, 100);
        assert_eq!(
            full,
            "~/\u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}/\u{1f600}/e\u{0301}"
        );
        let cut = short_path(path, home, 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.contains('\u{2026}'));
        assert_eq!(short_path("/\u{1f600}", "", 10), "/\u{1f600}");
    }

    #[test]
    fn short_path_max_chars_one_and_two() {
        assert_eq!(short_path("/abc", "", 1), "\u{2026}");
        assert_eq!(short_path("/abc", "", 2), "\u{2026}c");
    }

    // short_path returns one char when max_chars is 0
    #[test]
    fn short_path_max_chars_zero() {
        let s = short_path("/abc", "", 0);
        assert_eq!(s.chars().count(), 0);
    }

    #[test]
    fn spark_points_nan_and_infinity() {
        let vals = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5];
        let pts = spark_points(&vals, 90.0, 10.0, 1.0);
        assert_eq!(pts.len(), 4);
        assert!((pts[0].1 - 10.0).abs() < 1e-6);
        assert!((pts[1].1 - 0.0).abs() < 1e-6);
        assert!((pts[2].1 - 10.0).abs() < 1e-6);
        assert!((pts[3].1 - 5.0).abs() < 1e-6);
    }

    #[test]
    fn spark_points_clamps_and_zero_max() {
        let vals = [-1.0f32, 0.5, 2.0];
        let pts = spark_points(&vals, 100.0, 10.0, 1.0);
        assert!((pts[0].1 - 10.0).abs() < 1e-6);
        assert!((pts[1].1 - 5.0).abs() < 1e-6);
        assert!((pts[2].1 - 0.0).abs() < 1e-6);

        let pts0 = spark_points(&[0.5f32, 1.0], 100.0, 10.0, 0.0);
        assert!((pts0[0].1 - 5.0).abs() < 1e-6);
        assert!((pts0[1].1 - 0.0).abs() < 1e-6);

        let ptsn = spark_points(&[0.5f32, 1.0], 100.0, 10.0, -3.0);
        assert!((ptsn[0].1 - 5.0).abs() < 1e-6);
        assert!((ptsn[1].1 - 0.0).abs() < 1e-6);
    }

    #[test]
    fn spark_points_degenerate_dimensions() {
        let vals = [0.0f32, 1.0];
        assert!(spark_points(&vals, 0.0, 10.0, 1.0).is_empty());
        assert!(spark_points(&vals, 100.0, 0.0, 1.0).is_empty());
        assert!(spark_points(&vals, -5.0, 10.0, 1.0).is_empty());
        assert!(spark_points(&[1.0f32], 100.0, 10.0, 1.0).is_empty());
        assert!(spark_points(&[], 100.0, 10.0, 1.0).is_empty());
    }

    #[test]
    fn fmt_pct_negative_and_large() {
        assert_eq!(fmt_pct(-5.0), "-5%");
        assert_eq!(fmt_pct(-0.4), "0%");
        assert_eq!(fmt_pct(1_000_000_000.0), "1000000000%");
        assert_eq!(fmt_pct(f32::NAN), "0%");
    }

    #[test]
    fn hex_rgba_alpha_edges() {
        assert_eq!(hex_rgba("#5eead4", 0.0), "rgba(94,234,212,0)");
        assert_eq!(hex_rgba("#5eead4", 0.5), "rgba(94,234,212,0.5)");
        assert_eq!(hex_rgba("#000000", 1.0), "rgba(0,0,0,1)");
    }

    #[test]
    fn ring_markup_zero_and_hundred() {
        assert_eq!(
            ring_markup(0.0),
            "0<span size=\"70%\" alpha=\"60%\">%</span>"
        );
        assert_eq!(
            ring_markup(100.0),
            "100<span size=\"70%\" alpha=\"60%\">%</span>"
        );
        assert_eq!(
            ring_markup(-3.0),
            "-3<span size=\"70%\" alpha=\"60%\">%</span>"
        );
        assert_eq!(
            ring_markup(f32::NAN),
            "0<span size=\"70%\" alpha=\"60%\">%</span>"
        );
        assert_eq!(
            ring_markup(99.5),
            "100<span size=\"70%\" alpha=\"60%\">%</span>"
        );
    }

    #[test]
    fn rounded_rect_degenerate_sizes() {
        let surface = gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, 16, 16)
            .expect("surface");
        let cr = gtk4::cairo::Context::new(&surface).expect("context");
        rounded_rect(&cr, 0.0, 0.0, 0.0, 10.0, 3.0);
        assert!(!cr.has_current_point().unwrap());
        rounded_rect(&cr, 0.0, 0.0, 10.0, 0.0, 3.0);
        assert!(!cr.has_current_point().unwrap());
        rounded_rect(&cr, 0.0, 0.0, 10.0, 10.0, -5.0);
        assert!(cr.has_current_point().unwrap());
    }

    #[test]
    fn plate_rect_from_panel() {
        let r = plate(1000.0, 1280.0, 800.0).expect("plate");
        assert!((r[0] - 986.0).abs() < 1e-4);
        assert!((r[1] - 10.0).abs() < 1e-4);
        assert!((r[2] - (1270.0 - 986.0)).abs() < 1e-4);
        assert!((r[3] - 780.0).abs() < 1e-4);
    }

    #[test]
    fn plate_rect_degenerate() {
        assert!(plate(1000.0, 0.0, 800.0).is_none());
        assert!(plate(1000.0, 1280.0, 0.0).is_none());
        assert!(plate(2000.0, 1280.0, 800.0).is_none());
        assert!(plate(1000.0, 1280.0, 15.0).is_none());
    }

    #[test]
    fn rounded_rect_path_extents() {
        let surface = gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, 16, 16)
            .expect("surface");
        let cr = gtk4::cairo::Context::new(&surface).expect("context");
        rounded_rect(&cr, 1.0, 2.0, 8.0, 6.0, 2.0);
        let (x1, y1, x2, y2) = cr.path_extents().expect("extents");
        assert!((x1 - 1.0).abs() < 1e-6);
        assert!((y1 - 2.0).abs() < 1e-6);
        assert!((x2 - 9.0).abs() < 1e-6);
        assert!((y2 - 8.0).abs() < 1e-6);
    }
}
