use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wish {
    pub motion: Mode,
    pub contrast: Mode,
    pub desk_still: bool,
    pub desk_contrast: bool,
    pub scale: f64,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            motion: Mode::Auto,
            contrast: Mode::Auto,
            desk_still: false,
            desk_contrast: false,
            scale: 1.0,
        }
    }
}

thread_local! {
    static WISH: RefCell<Wish> = RefCell::new(Wish::default());
    static OWN: Cell<bool> = const { Cell::new(false) };
    static OVERRIDE: Cell<bool> = const { Cell::new(false) };
    static TEST: Cell<bool> = const { Cell::new(false) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
    static CALLBACK: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

pub fn mode(text: &str) -> Mode {
    let t = text.trim();
    if t.eq_ignore_ascii_case("on") {
        Mode::On
    } else if t.eq_ignore_ascii_case("off") {
        Mode::Off
    } else {
        Mode::Auto
    }
}

fn resolve(w: &Wish) -> (bool, bool) {
    let still = match w.motion {
        Mode::On => true,
        Mode::Off => false,
        Mode::Auto => w.desk_still,
    };
    let contrast = match w.contrast {
        Mode::On => true,
        Mode::Off => false,
        Mode::Auto => w.desk_contrast,
    };
    (still, contrast)
}

pub fn still() -> bool {
    WISH.with(|w| resolve(&w.borrow()).0)
}

pub fn contrast() -> bool {
    WISH.with(|w| resolve(&w.borrow()).1)
}

fn clamp_scale(v: f64) -> f64 {
    let v = if v.is_finite() { v } else { 1.0 };
    let v = v.clamp(0.5, 3.0);
    (v * 20.0).round() / 20.0
}

pub fn scale() -> f64 {
    WISH.with(|w| clamp_scale(w.borrow().scale))
}

fn current_values() -> (bool, bool, f64) {
    WISH.with(|w| {
        let w = w.borrow();
        let (s, c) = resolve(&w);
        (s, c, clamp_scale(w.scale))
    })
}

fn call_on_change() {
    let cb = CALLBACK.with(|c| c.borrow().clone());
    if let Some(f) = cb {
        f();
    }
}

fn refresh(settings: &Settings) {
    OWN.with(|o| o.set(true));
    if OVERRIDE.with(|o| o.get()) {
        if settings.find_property("gtk-enable-animations").is_some() {
            settings.reset_property("gtk-enable-animations");
        }
        OVERRIDE.with(|o| o.set(false));
    }
    if !TEST.with(|t| t.get()) {
        read_all_from_gtk(settings);
    }
    if still() && settings.find_property("gtk-enable-animations").is_some() {
        let value = settings.property_value("gtk-enable-animations");
        let enabled = value.get::<bool>().unwrap_or(true);
        if enabled {
            settings.set_gtk_enable_animations(false);
            OVERRIDE.with(|o| o.set(true));
        }
    }
    OWN.with(|o| o.set(false));
}

fn read_desk_contrast(settings: &Settings) {
    if settings.find_property("gtk-interface-contrast").is_some() {
        let value = settings.property_value("gtk-interface-contrast");
        if let Some((_, e)) = glib::EnumValue::from_value(&value) {
            let v = e.value();
            let more = v == 2;
            WISH.with(|w| {
                w.borrow_mut().desk_contrast = more;
            });
            return;
        }
    }
    if settings.find_property("gtk-theme-name").is_some() {
        let value = settings.property_value("gtk-theme-name");
        let name = value.get::<String>().unwrap_or_default();
        let more = name.starts_with("HighContrast");
        WISH.with(|w| {
            w.borrow_mut().desk_contrast = more;
        });
    }
}

fn read_desk_scale(settings: &Settings) {
    if crate::os::is_mac() {
        WISH.with(|w| w.borrow_mut().scale = 1.0);
        return;
    }
    if settings.find_property("gtk-xft-dpi").is_none() {
        WISH.with(|w| w.borrow_mut().scale = 1.0);
        return;
    }
    let value = settings.property_value("gtk-xft-dpi");
    let dpi = value.get::<i32>().unwrap_or(0);
    let s = if dpi <= 0 {
        1.0
    } else {
        (dpi as f64) / 1024.0 / 96.0
    };
    WISH.with(|w| w.borrow_mut().scale = clamp_scale(s));
}

fn read_desk_motion(settings: &Settings) {
    let mut still = false;
    if settings.find_property("gtk-interface-reduced-motion").is_some() {
        let value = settings.property_value("gtk-interface-reduced-motion");
        if let Some((_, e)) = glib::EnumValue::from_value(&value) {
            if e.value() == 1 {
                still = true;
            }
        }
    }
    if settings.find_property("gtk-enable-animations").is_some() {
        let value = settings.property_value("gtk-enable-animations");
        let enabled = value.get::<bool>().unwrap_or(true);
        if !enabled {
            still = true;
        }
    }
    WISH.with(|w| w.borrow_mut().desk_still = still);
}

fn read_all_from_gtk(settings: &Settings) {
    read_desk_motion(settings);
    read_desk_contrast(settings);
    read_desk_scale(settings);
}

fn test_wish(text: &str) -> Option<(bool, bool, f64)> {
    if text.trim().is_empty() {
        return None;
    }
    let mut still = false;
    let mut contrast = false;
    let mut scale = 1.0;
    for part in text.split(',') {
        let p = part.trim();
        if p.eq_ignore_ascii_case("still") {
            still = true;
        } else if p.eq_ignore_ascii_case("contrast") {
            contrast = true;
        } else if let Some(rest) = p.strip_prefix("scale=") {
            if let Ok(v) = rest.trim().parse::<f64>() {
                scale = clamp_scale(v);
            }
        }
    }
    Some((still, contrast, scale))
}

fn apply_test_wish(text: &str, settings: &Settings) {
    let Some((still, contrast, scale)) = test_wish(text) else {
        return;
    };
    let before = current_values();
    WISH.with(|w| {
        let mut w = w.borrow_mut();
        w.desk_still = still;
        w.desk_contrast = contrast;
        w.scale = scale;
    });
    refresh(settings);
    let after = current_values();
    if before != after {
        call_on_change();
    }
}

pub fn set_modes(motion: &str, contrast: &str) -> bool {
    let before = current_values();
    WISH.with(|w| {
        let mut w = w.borrow_mut();
        w.motion = mode(motion);
        w.contrast = mode(contrast);
    });
    if !TEST.with(|t| t.get()) {
        if let Ok(env) = std::env::var("VAANAM_TEST_DESK") {
            if let Some((still, contrast, scale)) = test_wish(&env) {
                TEST.with(|t| t.set(true));
                WISH.with(|w| {
                    let mut w = w.borrow_mut();
                    w.desk_still = still;
                    w.desk_contrast = contrast;
                    w.scale = scale;
                });
            }
        }
    }
    if gtk4::is_initialized_main_thread() {
        if let Some(settings) = Settings::default() {
            refresh(&settings);
        }
    }
    let after = current_values();
    before != after
}

pub fn start<F: Fn() + 'static>(on_change: F) {
    let cb: Rc<dyn Fn()> = Rc::new(on_change);
    CALLBACK.with(|c| {
        *c.borrow_mut() = Some(cb);
    });
    if STARTED.with(|s| s.get()) {
        return;
    }
    STARTED.with(|s| s.set(true));

    let Some(settings) = Settings::default() else {
        return;
    };

    if let Ok(env) = std::env::var("VAANAM_TEST_DESK") {
        if !env.trim().is_empty() {
            TEST.with(|t| t.set(true));
            apply_test_wish(&env, &settings);
            return;
        }
    }

    refresh(&settings);

    let names = [
        "gtk-enable-animations",
        "gtk-interface-reduced-motion",
        "gtk-interface-contrast",
        "gtk-theme-name",
        "gtk-xft-dpi",
    ];
    for name in names {
        if settings.find_property(name).is_none() {
            continue;
        }
        settings.connect_notify_local(Some(name), move |settings, _| {
            crate::crash::guard("calm", || {
                if OWN.with(|o| o.get()) {
                    return;
                }
                let before = current_values();
                refresh(settings);
                let after = current_values();
                if before != after {
                    call_on_change();
                }
            });
        });
    }
}

pub fn test_set(text: &str) {
    let t = text.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") {
        TEST.with(|x| x.set(false));
        let before = current_values();
        if let Some(settings) = Settings::default() {
            refresh(&settings);
        } else {
            WISH.with(|w| {
                let mut w = w.borrow_mut();
                w.desk_still = false;
                w.desk_contrast = false;
                w.scale = 1.0;
            });
        }
        let after = current_values();
        if before != after {
            call_on_change();
        }
        return;
    }
    TEST.with(|x| x.set(true));
    if let Some(settings) = Settings::default() {
        apply_test_wish(t, &settings);
    }
}

pub fn state_line() -> String {
    let (s, c, sc) = current_values();
    let motion = WISH.with(|w| match w.borrow().motion {
        Mode::Auto => "auto",
        Mode::On => "on",
        Mode::Off => "off",
    });
    let (desk_still, desk_contrast) = WISH.with(|w| {
        let w = w.borrow();
        (w.desk_still, w.desk_contrast)
    });
    format!(
        "CALM still={} contrast={} scale={:.2} motion={} desk_still={} desk_contrast={}",
        s, c, sc, motion, desk_still, desk_contrast
    )
}

pub fn scheme(chosen: &str, light: bool) -> Option<&'static str> {
    if contrast() && (chosen.is_empty() || chosen == "sky") {
        if light {
            Some("clear-light")
        } else {
            Some("clear-dark")
        }
    } else {
        None
    }
}

pub fn tune(css: &str) -> String {
    tune_with(css, scale(), contrast())
}

pub fn tune_with(css: &str, scale: f64, contrast: bool) -> String {
    let scale = clamp_scale(scale);
    if (scale - 1.0).abs() < f64::EPSILON && !contrast {
        return css.to_string();
    }
    let mut out = String::with_capacity(css.len());
    let bytes = css.as_bytes();
    let mut i = 0;
    let mut depth: usize = 0;
    let mut decl_start: usize = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'{' {
            out.push_str(&css[decl_start..i]);
            out.push('{');
            depth += 1;
            decl_start = i + 1;
            i += 1;
        } else if b == b'}' {
            if depth > 0 {
                let decl = &css[decl_start..i];
                out.push_str(&tune_decl(decl, scale, contrast));
                depth -= 1;
            } else {
                out.push_str(&css[decl_start..i]);
            }
            out.push('}');
            decl_start = i + 1;
            i += 1;
        } else if b == b';' && depth > 0 {
            let decl = &css[decl_start..i];
            out.push_str(&tune_decl(decl, scale, contrast));
            out.push(';');
            decl_start = i + 1;
            i += 1;
        } else {
            i += 1;
        }
    }
    if decl_start < css.len() {
        if depth > 0 {
            let decl = &css[decl_start..];
            out.push_str(&tune_decl(decl, scale, contrast));
        } else {
            out.push_str(&css[decl_start..]);
        }
    }
    out
}

fn tune_decl(decl: &str, scale: f64, contrast: bool) -> String {
    let Some(colon) = decl.find(':') else {
        return decl.to_string();
    };
    let prop = decl[..colon].trim();
    let value = &decl[colon + 1..];
    let mut new_value = value.to_string();

    if prop.eq_ignore_ascii_case("font-size") {
        new_value = scale_font_size(value, scale);
    }

    if contrast {
        if prop.eq_ignore_ascii_case("color") {
            new_value = contrast_color(&new_value);
        } else if prop.eq_ignore_ascii_case("opacity") {
            new_value = contrast_opacity(&new_value);
        } else if prop.eq_ignore_ascii_case("border")
            || prop.eq_ignore_ascii_case("border-color")
            || prop.eq_ignore_ascii_case("border-bottom")
            || prop.eq_ignore_ascii_case("border-right")
        {
            new_value = contrast_border(&new_value);
        } else if prop.eq_ignore_ascii_case("background-color") {
            new_value = contrast_background(&new_value);
        }
    }

    if new_value == value {
        decl.to_string()
    } else {
        format!("{}:{}", &decl[..colon], new_value)
    }
}

fn scale_font_size(value: &str, scale: f64) -> String {
    if (scale - 1.0).abs() < f64::EPSILON {
        return value.to_string();
    }
    let trimmed = value.trim();
    if trimmed.ends_with("/*cell*/") {
        return value.to_string();
    }
    let Some(px) = trimmed.strip_suffix("px") else {
        return value.to_string();
    };
    let Ok(n) = px.trim().parse::<f64>() else {
        return value.to_string();
    };
    let scaled = (n * scale * 10.0).round() / 10.0;
    let s = if (scaled.fract()).abs() < f64::EPSILON {
        format!("{}px", scaled as i64)
    } else {
        format!("{:.1}px", scaled)
    };
    let leading = &value[..value.len() - value.trim_start().len()];
    let trailing = &value[value.trim_end().len()..];
    format!("{}{}{}", leading, s, trailing)
}

fn parse_rgba(s: &str) -> Option<(u8, u8, u8, f64)> {
    let inner = s.trim().strip_prefix("rgba(")?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
    if parts.len() != 4 {
        return None;
    }
    let r = parts[0].parse::<u8>().ok()?;
    let g = parts[1].parse::<u8>().ok()?;
    let b = parts[2].parse::<u8>().ok()?;
    let a = parts[3].parse::<f64>().ok()?;
    Some((r, g, b, a))
}

fn replace_rgba_alpha(s: &str, f: impl Fn(u8, u8, u8, f64) -> Option<f64>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with("rgba(") {
            if let Some(rel_end) = s[i..].find(')') {
                let end = i + rel_end + 1;
                let token = &s[i..end];
                if let Some((r, g, b, a)) = parse_rgba(token) {
                    if let Some(na) = f(r, g, b, a) {
                        out.push_str(&format!("rgba({},{},{},{})", r, g, b, na));
                    } else {
                        out.push_str(token);
                    }
                } else {
                    out.push_str(token);
                }
                i = end;
                continue;
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn contrast_color(value: &str) -> String {
    replace_rgba_alpha(value, |_r, _g, _b, a| {
        if a < 0.85 {
            Some(0.95)
        } else {
            None
        }
    })
}

fn contrast_opacity(value: &str) -> String {
    let trimmed = value.trim();
    if let Ok(a) = trimmed.parse::<f64>() {
        if (0.25..0.85).contains(&a) {
            let leading = &value[..value.len() - value.trim_start().len()];
            let trailing = &value[value.trim_end().len()..];
            return format!("{}0.95{}", leading, trailing);
        }
    }
    value.to_string()
}

fn contrast_border(value: &str) -> String {
    let mut out = replace_rgba_alpha(value, |_r, _g, _b, a| {
        if a > 0.0 && a < 0.45 {
            Some(0.55)
        } else {
            None
        }
    });
    if out.contains("alpha(currentColor,") {
        out = out.replace("alpha(currentColor, 0.18)", "alpha(currentColor, 0.55)");
        out = out.replace("alpha(currentColor,0.18)", "alpha(currentColor,0.55)");
    }
    out
}

fn contrast_background(value: &str) -> String {
    replace_rgba_alpha(value, |r, g, b, a| {
        if r < 60 && g < 60 && b < 60 && (0.5..=1.0).contains(&a) {
            Some(1.0)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_parses() {
        assert_eq!(mode("on"), Mode::On);
        assert_eq!(mode(" OFF "), Mode::Off);
        assert_eq!(mode("auto"), Mode::Auto);
        assert_eq!(mode(""), Mode::Auto);
    }

    #[test]
    fn resolve_rules() {
        let mut w = Wish::default();
        assert_eq!(resolve(&w), (false, false));
        w.desk_still = true;
        w.desk_contrast = true;
        assert_eq!(resolve(&w), (true, true));
        w.motion = Mode::Off;
        w.contrast = Mode::Off;
        assert_eq!(resolve(&w), (false, false));
        w.motion = Mode::On;
        w.contrast = Mode::On;
        assert_eq!(resolve(&w), (true, true));
    }

    #[test]
    fn test_wish_parses() {
        assert_eq!(test_wish(""), None);
        assert_eq!(test_wish("still, contrast, scale=1.5"), Some((true, true, 1.5)));
        assert_eq!(test_wish("scale=9"), Some((false, false, 3.0)));
        assert_eq!(test_wish("scale=0.1"), Some((false, false, 0.5)));
    }

    #[test]
    fn tune_unchanged_at_one() {
        let css = "label { color: rgba(10,20,30,0.5); font-size: 13px; }";
        assert_eq!(tune_with(css, 1.0, false), css);
    }

    #[test]
    fn tune_scales_px() {
        let css = "label { font-size: 13px; }";
        assert_eq!(tune_with(css, 1.5, false), "label { font-size: 19.5px; }");
        let css2 = "label { font-size: 13.0px; }";
        assert_eq!(tune_with(css2, 1.5, false), "label { font-size: 19.5px; }");
    }

    #[test]
    fn tune_keeps_pt_and_cell() {
        let css = "label { font-size: 10pt; }";
        assert_eq!(tune_with(css, 1.5, false), css);
        let css2 = "label { font-size: 13.0px/*cell*/; }";
        assert_eq!(tune_with(css2, 1.5, false), css2);
    }

    #[test]
    fn tune_contrast_color() {
        let css = "label { color: rgba(10,20,30,0.5); }";
        assert_eq!(tune_with(css, 1.0, true), "label { color: rgba(10,20,30,0.95); }");
    }

    #[test]
    fn tune_contrast_background_light_stays() {
        let css = "label { background-color: rgba(200,200,200,0.5); }";
        assert_eq!(tune_with(css, 1.0, true), css);
    }

    #[test]
    fn tune_background_not_color() {
        let css = "label { background-color: rgba(10,20,30,0.5); }";
        assert_eq!(tune_with(css, 1.0, true), "label { background-color: rgba(10,20,30,1); }");
    }

    #[test]
    fn tune_opacity_zero_stays() {
        let css = "label { opacity: 0.0; }";
        assert_eq!(tune_with(css, 1.0, true), css);
    }

    #[test]
    fn tune_keeps_three_rules() {
        let css = "a { color: red; } b { font-size: 10px; } c { opacity: 0.5; }";
        let out = tune_with(css, 1.5, true);
        assert_eq!(
            out,
            "a { color: red; } b { font-size: 15px; } c { opacity: 0.95; }"
        );
    }

    #[test]
    fn tune_keeps_non_ascii() {
        let css = "label { font-family: \"Noto Sans \u{0ba4}\u{0bae}\u{0bbf}\u{0bb4}\u{0bcd}\"; } /* \u{00b7} */";
        let out = tune_with(css, 1.5, false);
        assert_eq!(out, css);
    }

    #[test]
    fn tune_nested_blocks() {
        let css = "@media screen { a { font-size: 10px; } }";
        let out = tune_with(css, 1.5, false);
        assert_eq!(out, "@media screen { a { font-size: 15px; } }");
    }

    #[test]
    fn scheme_choice() {
        WISH.with(|w| {
            let mut w = w.borrow_mut();
            w.contrast = Mode::On;
        });
        assert_eq!(scheme("", true), Some("clear-light"));
        assert_eq!(scheme("sky", false), Some("clear-dark"));
        assert_eq!(scheme("other", true), None);
        WISH.with(|w| w.borrow_mut().contrast = Mode::Off);
        assert_eq!(scheme("", true), None);
    }
}
