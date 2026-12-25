//! kolamglue.rs: the kolam of the day in the window.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::cairo;
use gtk4::glib;
use gtk4::prelude::*;

use crate::kolam;
use crate::kolamview;
use crate::themes;
use crate::State;

// ---- pure helpers ----

/// 28 days of counts: index 0 is today, then the days before it.
pub fn counts(times: &[i64], today: (i32, u32, u32), off: i64) -> Vec<((i32, u32, u32), usize)> {
    let mut days: Vec<(i32, u32, u32)> = Vec::with_capacity(28);
    for i in 0..28 {
        days.push(kolamview::day_before(today, i as i64));
    }
    let mut out: Vec<((i32, u32, u32), usize)> = days.iter().map(|&d| (d, 0)).collect();
    for &t in times {
        let d = kolamview::day_of(t, off);
        if d > today {
            continue;
        }
        if let Some(idx) = days.iter().position(|&x| x == d) {
            out[idx].1 += 1;
        }
    }
    out
}

/// File name for a saved kolam picture.
pub fn picture_name(d: (i32, u32, u32), kind: &str) -> String {
    let ext = if kind == "svg" { "svg" } else { "png" };
    format!("kolam-{:04}-{:02}-{:02}.{}", d.0, d.1, d.2, ext)
}

/// "#rrggbb" from floats, clamped to 0..1.
pub fn hex_of(rgb: [f32; 3]) -> String {
    let r = (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

fn hex_to_f64(hex: &str) -> [f64; 3] {
    let c = themes::hex_rgb(hex);
    [c[0] as f64, c[1] as f64, c[2] as f64]
}

fn mix_half_white(hex: &str) -> String {
    let c = themes::hex_rgb(hex);
    let r = (c[0] + 1.0) * 0.5;
    let g = (c[1] + 1.0) * 0.5;
    let b = (c[2] + 1.0) * 0.5;
    hex_of([r, g, b])
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn data_dir() -> PathBuf {
    if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("vaanam");
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".local").join("share").join("vaanam")
}

fn pictures_dir() -> PathBuf {
    if let Some(p) = glib::user_special_dir(glib::UserDirectory::Pictures) {
        if !p.as_os_str().is_empty() {
            return p.join("Vaanam");
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Vaanam")
}

fn date_text(d: (i32, u32, u32)) -> String {
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

fn done_today(d: (i32, u32, u32)) -> bool {
    let path = data_dir().join("kolam-done");
    match fs::read_to_string(&path) {
        Ok(s) => s.trim() == date_text(d),
        Err(_) => false,
    }
}

fn mark_done(d: (i32, u32, u32)) {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("kolam-done"), date_text(d));
}

// ---- glue ----

pub struct KolamGlue {
    pub medal: Rc<kolamview::Medallion>,
    pub view: Rc<kolamview::KolamView>,
    pub slot: gtk4::Box,
    caption: gtk4::Label,
    extra: Cell<usize>,
    info: Cell<Option<((i32, u32, u32), usize, usize)>>,
    own_key: Cell<Option<(String, bool, (i32, u32, u32))>>,
}

impl KolamGlue {
    pub fn new() -> Rc<Self> {
        let medal = kolamview::Medallion::new(132);
        let view = kolamview::KolamView::new();

        let slot = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        slot.set_halign(gtk4::Align::Center);
        slot.set_valign(gtk4::Align::Center);
        slot.set_visible(false);

        let caption = gtk4::Label::new(None);
        caption.add_css_class("vhud-foot");
        caption.set_halign(gtk4::Align::Center);
        caption.set_justify(gtk4::Justification::Center);

        slot.append(medal.widget());
        slot.append(&caption);

        Rc::new(KolamGlue {
            medal,
            view,
            slot,
            caption,
            extra: Cell::new(0),
            info: Cell::new(None),
            own_key: Cell::new(None),
        })
    }
}

pub fn wheel_choice(
    code: &str,
    day_on: bool,
    today: (i32, u32, u32),
) -> Option<([u32; 24], [f32; 4])> {
    let trimmed = code.trim();
    if !trimmed.is_empty() {
        if let Some(k) = kolam::Kolam::from_code(trimmed) {
            if let Some((bits, rgb)) = k.wheel_bits() {
                return Some((bits, [rgb[0], rgb[1], rgb[2], 2.0]));
            }
        }
    }
    if day_on {
        let k = kolam::of_day(today.0, today.1, today.2);
        if let Some((bits, rgb)) = k.wheel_bits() {
            return Some((bits, [rgb[0], rgb[1], rgb[2], 4.0]));
        }
    }
    None
}

fn colors_for(theme: &'static themes::Theme) -> (String, String, String) {
    let line = mix_half_white(theme.fg);
    let dot = theme.accent.to_string();
    let glow = theme.accent.to_string();
    (line, dot, glow)
}

pub fn wire(state: &Rc<RefCell<State>>) {
    let (medal, view) = {
        let s = state.borrow();
        (s.kolam.medal.clone(), s.kolam.view.clone())
    };

    {
        let weak = Rc::downgrade(state);
        medal.connect_clicked(move || {
 crate::crash::guard("clicked", || {
            if let Some(st) = weak.upgrade() {
                toggle(&st);
            }
        });
});
    }

    {
        let weak = Rc::downgrade(state);
        medal.connect_complete(move || {
 crate::crash::guard("complete", || {
            let Some(st) = weak.upgrade() else {
                return;
            };
            let off = crate::flow::utc_offset_now();
            let today = kolamview::day_of(now_secs(), off);
            if done_today(today) {
                return;
            }
            mark_done(today);
            let sky = {
                let s = st.borrow();
                s.sky.clone()
            };
            if let Some(sky) = sky {
                sky.ripple(0.85, 0.3, 0.8);
            }
            crate::toast(&st, "TODAY'S KOLAM IS COMPLETE", 3500);
        });
});
    }

    {
        let weak = Rc::downgrade(state);
        view.connect_closed(move || {
 crate::crash::guard("closed", || {
            if let Some(st) = weak.upgrade() {
                if let Some(t) = crate::active_term(&st) {
                    t.widget().grab_focus();
                }
            }
        });
});
    }

    {
        let weak = Rc::downgrade(state);
        view.connect_save(move |day, t, kind| {
 crate::crash::guard("save", || {
            if let Some(st) = weak.upgrade() {
                save_picture(&st, day, t, kind);
            }
        });
});
    }
}

fn save_picture(state: &Rc<RefCell<State>>, day: (i32, u32, u32), t: f64, kind: &str) {
    let (line_hex, dot_hex, glow_hex, bg, bg_hex) = {
        let s = state.borrow();
        let (l, d, g) = colors_for(s.theme);
        let bg = [s.theme.bg[0] as f64, s.theme.bg[1] as f64, s.theme.bg[2] as f64];
        (l, d, g, bg, hex_of(s.theme.bg))
    };
    let line = hex_to_f64(&line_hex);
    let dot = hex_to_f64(&dot_hex);
    let glow = hex_to_f64(&glow_hex);

    let dir = pictures_dir();
    if fs::create_dir_all(&dir).is_err() {
        crate::toast(state, "COULD NOT SAVE THE KOLAM", 2500);
        return;
    }
    let name = picture_name(day, kind);
    let path = dir.join(&name);
    let k = kolam::of_day(day.0, day.1, day.2);

    let ok = if kind == "svg" {
        let text = kolam::svg(&k, t, 1200.0, &line_hex, &dot_hex, Some(&bg_hex));
        fs::write(&path, text).is_ok()
    } else {
        let strokes = k.strokes(0.05);
        let mut surface = match cairo::ImageSurface::create(cairo::Format::ARgb32, 1600, 1600) {
            Ok(s) => s,
            Err(_) => {
                crate::toast(state, "COULD NOT SAVE THE KOLAM", 2500);
                return;
            }
        };
        {
            let cr = match cairo::Context::new(&surface) {
                Ok(c) => c,
                Err(_) => {
                    crate::toast(state, "COULD NOT SAVE THE KOLAM", 2500);
                    return;
                }
            };
            cr.set_source_rgb(bg[0], bg[1], bg[2]);
            let _ = cr.paint();
            kolamview::draw(&cr, &k, &strokes, t, 0.0, 0.0, 1600.0, line, dot, glow);
        }
        surface.flush();
        let stride = surface.stride() as usize;
        let data = match surface.data() {
            Ok(d) => d.to_vec(),
            Err(_) => {
                crate::toast(state, "COULD NOT SAVE THE KOLAM", 2500);
                return;
            }
        };
        // The cairo of this build has no PNG writer; GTK has one.
        let texture = gtk4::gdk::MemoryTexture::new(
            1600,
            1600,
            gtk4::gdk::MemoryFormat::B8g8r8a8Premultiplied,
            &glib::Bytes::from_owned(data),
            stride,
        );
        texture.save_to_png(&path).is_ok()
    };

    if ok {
        let msg = format!("KOLAM SAVED  \u{00b7}  {}", name);
        crate::toast(state, &msg, 3000);
    } else {
        crate::toast(state, "COULD NOT SAVE THE KOLAM", 2500);
    }
}

pub fn refresh(state: &Rc<RefCell<State>>) {
    let off = crate::flow::utc_offset_now();
    let today = kolamview::day_of(now_secs(), off);

    let flow = {
        let s = state.borrow();
        s.flow.clone()
    };
    let times: Vec<i64> = flow.stars().into_iter().map(|st| st.t).collect();

    let (medal, caption, slot, show_slot, mut extra, info, sky, my_kolam) = {
        let s = state.borrow();
        (
            s.kolam.medal.clone(),
            s.kolam.caption.clone(),
            s.kolam.slot.clone(),
            s.cfg.kolam_day,
            s.kolam.extra.get(),
            s.kolam.info.get(),
            s.sky.clone(),
            s.cfg.my_kolam.clone(),
        )
    };

    let code = my_kolam.trim().to_string();
    let key = (code.clone(), show_slot, today);
    let changed_own = {
        let s = state.borrow();
        let cur = s.kolam.own_key.take();
        let changed = cur.as_ref() != Some(&key);
        s.kolam.own_key.set(cur);
        changed
    };
    if changed_own {
        let choice = wheel_choice(&code, show_slot, today);
        if let Some(sky) = sky {
            sky.set_own(choice);
            let s = state.borrow();
            s.kolam.own_key.set(Some(key));
        }
    }

    let changed = medal.day() != today;
    if changed {
        medal.set_day(today);
        extra = 0;
        {
            let s = state.borrow();
            s.kolam.extra.set(0);
        }
    }

    let mut day_counts = counts(&times, today, off);
    if let Some(first) = day_counts.first_mut() {
        first.1 += extra;
    }
    let n = day_counts.first().map(|(_, c)| *c).unwrap_or(0);
    let past: Vec<usize> = day_counts.iter().skip(1).map(|(_, c)| *c).collect();
    let t = kolamview::progress(n, &past);
    medal.set_progress(t);

    let (dots, lines) = match info {
        Some((d, dots, lines)) if d == today => (dots, lines),
        _ => {
            let k = kolam::of_day(today.0, today.1, today.2);
            let dots = k.dots.len();
            let lines = k.loops();
            {
                let s = state.borrow();
                s.kolam.info.set(Some((today, dots, lines)));
            }
            (dots, lines)
        }
    };

    let (_, sub) = kolamview::caption(today, dots, lines, t);
    caption.set_text(&sub);
    slot.set_visible(show_slot);
}

pub fn command_not_kept(state: &Rc<RefCell<State>>) {
    {
        let s = state.borrow();
        s.kolam.extra.set(s.kolam.extra.get() + 1);
    }
    refresh(state);
}

pub fn recolor(state: &Rc<RefCell<State>>) {
    let (medal, view, line, dot, glow) = {
        let s = state.borrow();
        let (l, d, g) = colors_for(s.theme);
        (s.kolam.medal.clone(), s.kolam.view.clone(), l, d, g)
    };
    medal.set_colors(&line, &dot, &glow);
    view.set_colors(&line, &dot, &glow);
}

pub fn toggle(state: &Rc<RefCell<State>>) {
    let (view, medal, extra) = {
        let s = state.borrow();
        (
            s.kolam.view.clone(),
            s.kolam.medal.clone(),
            s.kolam.extra.get(),
        )
    };
    if view.is_open() {
        view.close();
        return;
    }
    let off = crate::flow::utc_offset_now();
    let today = kolamview::day_of(now_secs(), off);
    let flow = {
        let s = state.borrow();
        s.flow.clone()
    };
    let times: Vec<i64> = flow.stars().into_iter().map(|st| st.t).collect();
    let mut day_counts = counts(&times, today, off);
    if let Some(first) = day_counts.first_mut() {
        first.1 += extra;
    }
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    medal.set_day(today);
    view.open(today, day_counts, w, h);
}

pub fn key(state: &Rc<RefCell<State>>, name: &str) -> bool {
    let view = {
        let s = state.borrow();
        s.kolam.view.clone()
    };
    if !view.is_open() {
        return false;
    }
    view.key(name)
}

pub fn debug_line(state: &Rc<RefCell<State>>) -> String {
    let (medal, view, slot_vis, my_kolam, kolam_day) = {
        let s = state.borrow();
        (
            s.kolam.medal.clone(),
            s.kolam.view.clone(),
            s.kolam.slot.is_visible(),
            s.cfg.my_kolam.clone(),
            s.cfg.kolam_day,
        )
    };
    let off = crate::flow::utc_offset_now();
    let today = kolamview::day_of(now_secs(), off);
    let own = match wheel_choice(&my_kolam, kolam_day, today) {
        Some((_, m)) if (m[3] - 2.0).abs() < 0.5 => "code",
        Some(_) => "day",
        None => "none",
    };
    format!(
        "{} | {} slot={} own={}",
        medal.state_line(),
        view.state_line(),
        if slot_vis { 1 } else { 0 },
        own
    )
}

// ---- tests ----

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> (i32, u32, u32) {
        (y, m, d)
    }

    fn at(y: i32, m: u32, d: u32, h: i64) -> i64 {
        // days from civil, same as kolamview
        let y = y as i64 - if m <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m as i64 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;
        days * 86400 + h * 3600
    }

    #[test]
    fn counts_empty() {
        let c = counts(&[], day(2026, 12, 22), 0);
        assert_eq!(c.len(), 28);
        assert_eq!(c[0].0, day(2026, 12, 22));
        assert!(c.iter().all(|(_, n)| *n == 0));
    }

    #[test]
    fn counts_today_and_yesterday() {
        let today = day(2026, 12, 22);
        let times = vec![
            at(2026, 12, 22, 10),
            at(2026, 12, 22, 11),
            at(2026, 12, 21, 12),
        ];
        let c = counts(&times, today, 0);
        assert_eq!(c[0].1, 2);
        assert_eq!(c[1].1, 1);
    }

    #[test]
    fn counts_before_four() {
        let today = day(2026, 12, 22);
        let times = vec![at(2026, 12, 22, 3)];
        let c = counts(&times, today, 0);
        assert_eq!(c[0].1, 0);
        assert_eq!(c[1].1, 1);
    }

    #[test]
    fn counts_old_ignored() {
        let today = day(2026, 12, 22);
        let times = vec![at(2026, 11, 1, 12)];
        let c = counts(&times, today, 0);
        assert!(c.iter().all(|(_, n)| *n == 0));
    }

    #[test]
    fn counts_future_ignored() {
        let today = day(2026, 12, 22);
        let times = vec![at(2026, 12, 23, 12)];
        let c = counts(&times, today, 0);
        assert!(c.iter().all(|(_, n)| *n == 0));
    }

    #[test]
    fn picture_names() {
        assert_eq!(picture_name(day(2026, 12, 22), "png"), "kolam-2026-12-22.png");
        assert_eq!(picture_name(day(2026, 12, 22), "svg"), "kolam-2026-12-22.svg");
        assert_eq!(picture_name(day(2026, 12, 22), "jpg"), "kolam-2026-12-22.png");
    }

    #[test]
    fn hex_clamps() {
        assert_eq!(hex_of([0.0, 0.0, 0.0]), "#000000");
        assert_eq!(hex_of([1.0, 1.0, 1.0]), "#ffffff");
        assert_eq!(hex_of([-1.0, 2.0, 0.5]), "#00ff80");
    }

    #[test]
    fn wheel_choice_valid_code() {
        let today = day(2026, 12, 22);
        let r = wheel_choice("d3:1a90438c4", false, today);
        assert!(r.is_some());
        let (_, m) = r.unwrap();
        assert!((m[3] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_choice_wrong_code_day_on() {
        let today = day(2026, 12, 22);
        let r = wheel_choice("not-a-code", true, today);
        assert!(r.is_some());
        let (_, m) = r.unwrap();
        assert!((m[3] - 4.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_choice_wrong_code_day_off() {
        let today = day(2026, 12, 22);
        let r = wheel_choice("not-a-code", false, today);
        assert!(r.is_none());
    }

    #[test]
    fn wheel_choice_empty_code_day_on() {
        let today = day(2026, 12, 22);
        let r = wheel_choice("", true, today);
        assert!(r.is_some());
        let (_, m) = r.unwrap();
        assert!((m[3] - 4.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_choice_empty_code_day_off() {
        let today = day(2026, 12, 22);
        let r = wheel_choice("", false, today);
        assert!(r.is_none());
    }
}
