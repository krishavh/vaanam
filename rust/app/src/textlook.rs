use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, pango};
use serde_json::Value;
use vte4::prelude::*;

use crate::badges::Badges;
use crate::ghost::Ghost;
use crate::profiles::Profile;
use crate::schemes::{self, Rgb};
use crate::themes::Theme;

#[derive(Debug, Clone, PartialEq)]
pub struct TextLook {
    pub colours: String,
    pub colours_light: String,
    pub ground: Option<f32>,
    pub min_contrast: f64,
    pub fallback: Vec<String>,
    pub weight: i32,
    pub line_height: f64,
    pub cell_width: f64,
    pub bold_bright: bool,
    pub cursor_colour: String,
    pub text_blink: bool,
}

impl Default for TextLook {
    fn default() -> Self {
        Self {
            colours: String::new(),
            colours_light: String::new(),
            ground: None,
            min_contrast: 3.0,
            fallback: Vec::new(),
            weight: 0,
            line_height: 0.0,
            cell_width: 1.0,
            bold_bright: false,
            cursor_colour: String::new(),
            text_blink: true,
        }
    }
}

impl TextLook {
    pub fn read(&mut self, m: &serde_json::Map<String, Value>) {
        if let Some(v) = m.get("colours") {
            if let Some(s) = v.as_str() {
                self.colours = s.trim().to_string();
            }
        }
        if let Some(v) = m.get("colours_light") {
            if let Some(s) = v.as_str() {
                self.colours_light = s.trim().to_string();
            }
        }
        if let Some(v) = m.get("text_ground") {
            if let Some(g) = read_ground(v) {
                self.ground = g;
            }
        }
        if let Some(v) = m.get("min_contrast") {
            if let Some(n) = v.as_f64() {
                if n.is_finite() {
                    self.min_contrast = n.clamp(1.0, 7.0);
                }
            }
        }
        if let Some(v) = m.get("font_fallback") {
            if let Some(f) = read_fallback(v) {
                self.fallback = f;
            }
        }
        if let Some(v) = m.get("font_weight") {
            if let Some(w) = read_weight(v) {
                self.weight = w;
            }
        }
        if let Some(v) = m.get("line_height") {
            if let Some(n) = v.as_f64() {
                if n.is_finite() {
                    self.line_height = n.clamp(0.0, 2.0);
                }
            }
        }
        if let Some(v) = m.get("cell_width") {
            if let Some(n) = v.as_f64() {
                if n.is_finite() {
                    self.cell_width = n.clamp(1.0, 2.0);
                }
            }
        }
        if let Some(v) = m.get("bold_bright") {
            if let Some(b) = v.as_bool() {
                self.bold_bright = b;
            }
        }
        if let Some(v) = m.get("cursor_colour") {
            if let Some(s) = v.as_str() {
                self.cursor_colour = s.trim().to_string();
            }
        }
        if let Some(v) = m.get("text_blink") {
            if let Some(b) = v.as_bool() {
                self.text_blink = b;
            }
        }
    }
}

fn read_ground(v: &Value) -> Option<Option<f32>> {
    match v {
        Value::Null => Some(None),
        Value::String(s) => match s.trim() {
            "auto" => Some(None),
            "clear" => Some(Some(0.0)),
            "half" => Some(Some(0.5)),
            "most" => Some(Some(0.8)),
            "full" => Some(Some(1.0)),
            _ => None,
        },
        Value::Number(n) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .map(|x| Some(x.clamp(0.0, 1.0) as f32)),
        _ => None,
    }
}

fn read_fallback(v: &Value) -> Option<Vec<String>> {
    let mut out = Vec::new();
    match v {
        Value::String(s) => {
            for part in s.split(',') {
                push_fallback(&mut out, part);
            }
        }
        Value::Array(a) => {
            for item in a {
                if let Some(s) = item.as_str() {
                    push_fallback(&mut out, s);
                }
            }
        }
        _ => return None,
    }
    out.truncate(8);
    Some(out)
}

fn push_fallback(out: &mut Vec<String>, raw: &str) {
    let mut s = String::new();
    for ch in raw.trim().chars() {
        if ch == ',' || ch.is_control() {
            continue;
        }
        s.push(ch);
    }
    if !s.is_empty() && !out.iter().any(|x| x == &s) {
        out.push(s);
    }
}

fn read_weight(v: &Value) -> Option<i32> {
    match v {
        Value::String(s) => match s.trim() {
            "auto" => Some(0),
            "light" => Some(300),
            "normal" => Some(400),
            "medium" => Some(500),
            "semibold" => Some(600),
            "bold" => Some(700),
            _ => None,
        },
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()).map(|x| x.clamp(100.0, 900.0) as i32),
        _ => None,
    }
}

pub fn order(
    preview: Option<&str>,
    rule: Option<&str>,
    profile: Option<&str>,
    look: &TextLook,
    desktop_light: bool,
    known: &dyn Fn(&str) -> bool,
) -> (String, &'static str) {
    let accept = |s: &str| -> bool { s == "sky" || known(s) };

    if let Some(s) = preview {
        let s = s.trim();
        if !s.is_empty() && accept(s) {
            return (s.to_string(), "preview");
        }
    }
    if let Some(s) = rule {
        let s = s.trim();
        if !s.is_empty() && accept(s) {
            return (s.to_string(), "rule");
        }
    }
    if let Some(s) = profile {
        let s = s.trim();
        if !s.is_empty() && accept(s) {
            return (s.to_string(), "profile");
        }
    }
    if desktop_light {
        let s = look.colours_light.trim();
        if !s.is_empty() && accept(s) {
            return (s.to_string(), "desktop");
        }
    }
    let s = look.colours.trim();
    if !s.is_empty() && accept(s) {
        return (s.to_string(), "config");
    }
    ("sky".to_string(), "sky")
}

thread_local! {
    static DESKTOP_LIGHT: RefCell<bool> = const { RefCell::new(false) };
    static OWN_SCHEMES: RefCell<Rc<Vec<schemes::Scheme>>> = RefCell::new(Rc::new(Vec::new()));
    static CSS_PROVIDER: RefCell<Option<gtk4::CssProvider>> = const { RefCell::new(None) };
    static CSS_RULES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

pub fn set_desktop_light(light: bool) -> bool {
    DESKTOP_LIGHT.with(|c| {
        let old = *c.borrow();
        if old == light {
            false
        } else {
            *c.borrow_mut() = light;
            true
        }
    })
}

pub fn desktop_light() -> bool {
    DESKTOP_LIGHT.with(|c| *c.borrow())
}

pub fn own_schemes() -> Rc<Vec<schemes::Scheme>> {
    OWN_SCHEMES.with(|c| c.borrow().clone())
}

pub fn set_own_schemes(v: Vec<schemes::Scheme>) {
    OWN_SCHEMES.with(|c| *c.borrow_mut() = Rc::new(v));
}

fn rgba(hex: &str) -> gdk::RGBA {
    match schemes::parse_hex(hex) {
        Some(c) => rgba_rgb(c),
        None => gdk::RGBA::new(0.0, 0.0, 0.0, 1.0),
    }
}

fn rgba_rgb(c: Rgb) -> gdk::RGBA {
    gdk::RGBA::new(
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        1.0,
    )
}

fn rgb_from_f32(c: [f32; 3]) -> Rgb {
    [
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn ground_css(rgb: Rgb, alpha: f32) -> (String, String) {
    let a = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let pct = (a * 100.0).round() as u32;
    let class = format!(
        "vg-{:02x}{:02x}{:02x}-{:02}",
        rgb[0], rgb[1], rgb[2], pct
    );
    let rule = format!(
        ".{} {{ background-color: rgba({},{},{},{:.3}); box-shadow: 0 0 0 7px rgba({},{},{},{:.3}); border-radius: 1px; }}",
        class, rgb[0], rgb[1], rgb[2], a, rgb[0], rgb[1], rgb[2], a
    );
    (class, rule)
}

fn ensure_rule(class: &str, rule: &str) {
    let need = CSS_RULES.with(|m| !m.borrow().contains_key(class));
    if !need {
        return;
    }

    let all = CSS_RULES.with(|m| {
        let mut m = m.borrow_mut();
        m.insert(class.to_string(), rule.to_string());
        let mut v: Vec<String> = m.values().cloned().collect();
        v.sort();
        v.join("\n")
    });

    let existing = CSS_PROVIDER.with(|p| p.borrow().clone());
    let provider = if let Some(p) = existing {
        p
    } else {
        let p = gtk4::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &p,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        } else {
            eprintln!("textlook: no display for css provider");
        }
        CSS_PROVIDER.with(|slot| {
            *slot.borrow_mut() = Some(p.clone());
        });
        p
    };

    let _ = provider.load_from_string(&all);
}

fn selection_text(accent: &str) -> Rgb {
    match schemes::parse_hex(accent) {
        Some(c) => schemes::on(c),
        None => [255, 255, 255],
    }
}

fn cursor_override(setting: &str, fg: Rgb, default: Rgb) -> Rgb {
    let s = setting.trim();
    if s.is_empty() {
        default
    } else if s == "text" {
        fg
    } else if let Some(c) = schemes::parse_hex(s) {
        c
    } else {
        default
    }
}

fn nearest_weight(w: i32) -> pango::Weight {
    match w {
        ..=149 => pango::Weight::Thin,
        150..=249 => pango::Weight::Ultralight,
        250..=349 => pango::Weight::Light,
        350..=449 => pango::Weight::Normal,
        450..=549 => pango::Weight::Medium,
        550..=649 => pango::Weight::Semibold,
        650..=749 => pango::Weight::Bold,
        750..=849 => pango::Weight::Ultrabold,
        _ => pango::Weight::Heavy,
    }
}

pub struct Dress {
    look: RefCell<TextLook>,
    profile: RefCell<Option<Rc<Profile>>>,
    rule: RefCell<Option<String>>,
    preview: RefCell<Option<String>>,
    ground_class: RefCell<Option<String>>,
    last_state: RefCell<String>,
}

impl Dress {
    pub fn new(look: &TextLook) -> Dress {
        Dress {
            look: RefCell::new(look.clone()),
            profile: RefCell::new(None),
            rule: RefCell::new(None),
            preview: RefCell::new(None),
            ground_class: RefCell::new(None),
            last_state: RefCell::new("COLOURS -".to_string()),
        }
    }

    pub fn set_look(&self, look: &TextLook) {
        *self.look.borrow_mut() = look.clone();
    }

    pub fn set_profile(&self, p: Option<Rc<Profile>>) {
        *self.profile.borrow_mut() = p;
    }

    pub fn profile(&self) -> Option<Rc<Profile>> {
        self.profile.borrow().clone()
    }

    pub fn set_rule(&self, id: Option<&str>) -> bool {
        let new = norm_id(id);
        let old = self.rule.borrow().clone();
        if old == new {
            false
        } else {
            *self.rule.borrow_mut() = new;
            true
        }
    }

    pub fn set_preview(&self, id: Option<&str>) -> bool {
        let new = norm_id(id);
        let old = self.preview.borrow().clone();
        if old == new {
            false
        } else {
            *self.preview.borrow_mut() = new;
            true
        }
    }

    fn resolve(&self) -> (String, &'static str) {
        let look = self.look.borrow().clone();
        let preview = self.preview.borrow().clone();
        let rule = self.rule.borrow().clone();
        let profile_id = self.profile().and_then(|p| p.colours.clone());
        let own = own_schemes();
        let known = |id: &str| id == "sky" || schemes::find(id, &own).is_some();
        let (id, from) = order(
            preview.as_deref(),
            rule.as_deref(),
            profile_id.as_deref(),
            &look,
            desktop_light(),
            &known,
        );
        let high = crate::calm::scheme("", crate::deskmode::wants_light());
        with_contrast((id, from), high)
    }

    pub fn wanted(&self) -> String {
        self.resolve().0
    }

    pub fn font(&self, base: &pango::FontDescription) -> pango::FontDescription {
        let mut f = base.clone();
        let look = self.look.borrow().clone();

        if !look.fallback.is_empty() {
            let base_family = base.family().map(|s| s.to_string()).unwrap_or_default();
            let fam = if base_family.is_empty() {
                look.fallback.join(",")
            } else {
                format!("{},{}", base_family, look.fallback.join(","))
            };
            f.set_family(&fam);
        }

        if look.weight > 0 {
            f.set_weight(nearest_weight(look.weight));
        }

        if let Some(p) = self.profile() {
            if let Some(sz) = p.font_size {
                let pts = sz as f64;
                f.set_size((pts * pango::SCALE as f64) as i32);
            }
        }

        f
    }

    pub fn shape(&self, term: &vte4::Terminal) {
        let look = self.look.borrow().clone();
        let lh = if look.line_height > 0.0 {
            look.line_height
        } else if crate::omarchy::here() {
            1.0
        } else {
            1.12
        };
        let cw = look.cell_width;
        let bold = look.bold_bright;
        let blink = if look.text_blink {
            vte4::TextBlinkMode::Always
        } else {
            vte4::TextBlinkMode::Never
        };

        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_cell_height_scale(lh);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_cell_width_scale(cw);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_bold_is_bright(bold);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_text_blink_mode(blink);
        }));
    }

    pub fn paint(
        &self,
        term: &vte4::Terminal,
        root: &gtk4::Overlay,
        ghost: &Ghost,
        badges: &Badges,
        theme: &'static Theme,
    ) {
        let look = self.look.borrow().clone();
        let (id, from) = self.resolve();

        if id == "sky" {
            self.paint_sky(term, root, ghost, badges, theme, &look, from);
            return;
        }

        let own = own_schemes();
        if let Some(scheme) = schemes::find(&id, &own) {
            self.paint_scheme(term, root, ghost, badges, theme, &look, scheme, from);
        } else {
            self.paint_sky(term, root, ghost, badges, theme, &look, from);
        }
    }

    fn paint_sky(
        &self,
        term: &vte4::Terminal,
        root: &gtk4::Overlay,
        ghost: &Ghost,
        badges: &Badges,
        theme: &'static Theme,
        look: &TextLook,
        from: &'static str,
    ) {
        badges.set_ground(None);
        badges.set_colors(theme.fg, theme.accent);

        let fg_rgb = schemes::parse_hex(theme.fg).unwrap_or([0, 0, 0]);
        let bg_rgb = rgb_from_f32(theme.bg);
        let fg = rgba_rgb(fg_rgb);
        let bg = gdk::RGBA::new(theme.bg[0], theme.bg[1], theme.bg[2], 0.0);

        let mut pal: Vec<gdk::RGBA> = Vec::with_capacity(16);
        for i in 0..16 {
            let mut c = schemes::parse_hex(theme.palette[i]).unwrap_or([0, 0, 0]);
            if (1..=6).contains(&i) || (8..=14).contains(&i) {
                c = schemes::lift(c, bg_rgb, look.min_contrast);
            }
            pal.push(rgba_rgb(c));
        }

        let default_cursor = schemes::parse_hex(theme.cursor).unwrap_or(fg_rgb);
        let cursor_rgb = cursor_override(&look.cursor_colour, fg_rgb, default_cursor);
        let cursor_text_rgb = schemes::on(cursor_rgb);

        let omarchy_look = crate::omarchy::look(theme);
        let cursor_fg_rgb = if omarchy_look.is_some() {
            schemes::parse_hex(theme.palette[0]).unwrap_or([5, 6, 10])
        } else {
            [5, 6, 10]
        };
        let cursor_fg = if look.cursor_colour.trim().is_empty() {
            rgba_rgb(cursor_fg_rgb)
        } else {
            rgba_rgb(cursor_text_rgb)
        };

        let highlight = rgba(omarchy_look.map_or(theme.accent, |l| l.selection.0));
        let highlight_fg = match omarchy_look {
            Some(l) => Some(rgba(l.selection.1)),
            None => Some(rgba_rgb(selection_text(theme.accent))),
        };

        let pal_refs: Vec<&gdk::RGBA> = pal.iter().collect();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_colors(Some(&fg), Some(&bg), &pal_refs);
        }));
        crate::piclayer::note_palette(term, &pal);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_color_cursor(Some(&rgba_rgb(cursor_rgb)));
            term.set_color_cursor_foreground(Some(&cursor_fg));
            term.set_color_highlight(Some(&highlight));
            term.set_color_highlight_foreground(highlight_fg.as_ref());
            term.set_color_bold(None);
        }));

        ghost.set_fg(theme.fg);
        ghost.set_accent(theme.accent);

        let ground_alpha = look.ground.unwrap_or(0.0);
        self.apply_ground(root, Some(bg_rgb), ground_alpha);

        let worst = schemes::worst(fg_rgb, bg_rgb, ground_alpha);
        let state = format!(
            "COLOURS name=sky from={} ground={:.2} worst={:.1} fg={} bg={} bold_bright={}",
            from,
            ground_alpha,
            worst,
            schemes::hex(fg_rgb),
            schemes::hex(bg_rgb),
            look.bold_bright
        );
        *self.last_state.borrow_mut() = state;
    }

    fn paint_scheme(
        &self,
        term: &vte4::Terminal,
        root: &gtk4::Overlay,
        ghost: &Ghost,
        badges: &Badges,
        theme: &'static Theme,
        look: &TextLook,
        scheme: &schemes::Scheme,
        from: &'static str,
    ) {
        let d = schemes::dress(scheme, look.ground, look.min_contrast);

        let fg = rgba_rgb(d.fg);
        let bg = gdk::RGBA::new(
            d.bg[0] as f32 / 255.0,
            d.bg[1] as f32 / 255.0,
            d.bg[2] as f32 / 255.0,
            0.0,
        );
        let pal: Vec<gdk::RGBA> = d.palette.iter().map(|c| rgba_rgb(*c)).collect();
        let pal_refs: Vec<&gdk::RGBA> = pal.iter().collect();

        let cursor_rgb = cursor_override(&look.cursor_colour, d.fg, d.cursor);
        let cursor_text_rgb = schemes::on(cursor_rgb);

        let accent_base = schemes::parse_hex(theme.accent).unwrap_or(d.fg);
        let accent = schemes::lift(accent_base, scheme.bg, 3.0);
        let accent_text = schemes::on(accent);

        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_colors(Some(&fg), Some(&bg), &pal_refs);
        }));
        crate::piclayer::note_palette(term, &pal);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_color_cursor(Some(&rgba_rgb(cursor_rgb)));
            term.set_color_cursor_foreground(Some(&rgba_rgb(cursor_text_rgb)));
            term.set_color_highlight(Some(&rgba_rgb(accent)));
            term.set_color_highlight_foreground(Some(&rgba_rgb(accent_text)));
            term.set_color_bold(None);
        }));

        let fg_hex = schemes::hex(d.fg);
        let accent_hex = schemes::hex(accent);
        ghost.set_fg(&fg_hex);
        ghost.set_accent(&accent_hex);
        badges.set_ground(Some(d.bg));
        badges.set_colors(&fg_hex, &accent_hex);

        self.apply_ground(root, Some(d.bg), d.ground);

        let state = format!(
            "COLOURS name={} from={} ground={:.2} worst={:.1} fg={} bg={} bold_bright={}",
            scheme.id,
            from,
            d.ground,
            d.worst,
            fg_hex,
            schemes::hex(d.bg),
            look.bold_bright
        );
        *self.last_state.borrow_mut() = state;
    }

    fn apply_ground(&self, root: &gtk4::Overlay, rgb: Option<Rgb>, alpha: f32) {
        let old = self.ground_class.borrow().clone();
        let new = match rgb {
            Some(c) if alpha.is_finite() && alpha > 0.0 => {
                let (class, rule) = ground_css(c, alpha);
                ensure_rule(&class, &rule);
                Some(class)
            }
            _ => None,
        };

        if old == new {
            return;
        }

        if let Some(old) = old {
            root.remove_css_class(&old);
        }
        if let Some(new) = &new {
            root.add_css_class(new);
        }
        *self.ground_class.borrow_mut() = new;
    }

    pub fn state_line(&self) -> String {
        self.last_state.borrow().clone()
    }
}

fn norm_id(id: Option<&str>) -> Option<String> {
    id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The colour to use for a foreground: the high-contrast one when the user asked for it and the
/// colours are the sky's own, else the found one.
fn with_contrast(found: (String, &'static str), high: Option<&'static str>) -> (String, &'static str) {
    match high {
        Some(id) if found.1 == "sky" => (id.to_string(), "contrast"),
        _ => found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> serde_json::Map<String, Value> {
        match v {
            Value::Object(m) => m,
            _ => serde_json::Map::new(),
        }
    }

    #[test]
    fn read_colours_and_light() {
        let mut l = TextLook::default();
        l.read(&map(json!({"colours": "  nord  ", "colours_light": "solarized"})));
        assert_eq!(l.colours.as_str(), "nord");
        assert_eq!(l.colours_light.as_str(), "solarized");
        l.read(&map(json!({"colours": 7, "colours_light": null})));
        assert_eq!(l.colours.as_str(), "nord");
        assert_eq!(l.colours_light.as_str(), "solarized");
    }

    #[test]
    fn read_ground_words_and_numbers() {
        let mut l = TextLook::default();
        l.read(&map(json!({"text_ground": "auto"})));
        assert_eq!(l.ground, None);
        l.read(&map(json!({"text_ground": "clear"})));
        assert_eq!(l.ground, Some(0.0));
        l.read(&map(json!({"text_ground": "half"})));
        assert_eq!(l.ground, Some(0.5));
        l.read(&map(json!({"text_ground": "most"})));
        assert_eq!(l.ground, Some(0.8));
        l.read(&map(json!({"text_ground": "full"})));
        assert_eq!(l.ground, Some(1.0));
        l.read(&map(json!({"text_ground": 2.5})));
        assert_eq!(l.ground, Some(1.0));
        l.read(&map(json!({"text_ground": -1})));
        assert_eq!(l.ground, Some(0.0));
        l.read(&map(json!({"text_ground": "odd"})));
        assert_eq!(l.ground, Some(0.0));
        l.read(&map(json!({"text_ground": 0.25})));
        assert_eq!(l.ground, Some(0.25));
        l.read(&map(json!({"text_ground": "odd"})));
        assert_eq!(l.ground, Some(0.25));
        l.read(&map(json!({"text_ground": 7})));
        assert_eq!(l.ground, Some(1.0));
        l.read(&map(json!({"text_ground": true})));
        assert_eq!(l.ground, Some(1.0));
        l.read(&map(json!({"text_ground": null})));
        assert_eq!(l.ground, None);
    }

    #[test]
    fn read_min_contrast_and_sizes() {
        let mut l = TextLook::default();
        l.read(&map(json!({"min_contrast": 0.2, "line_height": 9, "cell_width": 0.1})));
        assert_eq!(l.min_contrast, 1.0);
        assert_eq!(l.line_height, 2.0);
        assert_eq!(l.cell_width, 1.0);
        l.read(&map(json!({"min_contrast": 9, "line_height": 1.5, "cell_width": 1.5})));
        assert_eq!(l.min_contrast, 7.0);
        assert_eq!(l.line_height, 1.5);
        assert_eq!(l.cell_width, 1.5);
        l.read(&map(json!({"min_contrast": "x", "line_height": "x", "cell_width": null})));
        assert_eq!(l.min_contrast, 7.0);
        assert_eq!(l.line_height, 1.5);
        assert_eq!(l.cell_width, 1.5);
    }

    #[test]
    fn read_fallback_text_and_list() {
        let mut l = TextLook::default();
        l.read(&map(json!({"font_fallback": " Noto Sans, DejaVu Sans ,, "})));
        assert_eq!(l.fallback, vec!["Noto Sans".to_string(), "DejaVu Sans".to_string()]);
        l.read(&map(json!({"font_fallback": ["A", "B", 3, null, "A"]})));
        assert_eq!(l.fallback, vec!["A".to_string(), "B".to_string()]);
        l.read(&map(json!({"font_fallback": 42})));
        assert_eq!(l.fallback, vec!["A".to_string(), "B".to_string()]);
        l.read(&map(json!({"font_fallback": null})));
        assert_eq!(l.fallback, vec!["A".to_string(), "B".to_string()]);
        l.read(&map(json!({"font_fallback": "C"})));
        assert_eq!(l.fallback, vec!["C".to_string()]);
    }

    #[test]
    fn read_weight_words_and_numbers() {
        let mut l = TextLook::default();
        l.read(&map(json!({"font_weight": "auto"})));
        assert_eq!(l.weight, 0);
        l.read(&map(json!({"font_weight": "light"})));
        assert_eq!(l.weight, 300);
        l.read(&map(json!({"font_weight": "normal"})));
        assert_eq!(l.weight, 400);
        l.read(&map(json!({"font_weight": "medium"})));
        assert_eq!(l.weight, 500);
        l.read(&map(json!({"font_weight": "semibold"})));
        assert_eq!(l.weight, 600);
        l.read(&map(json!({"font_weight": "bold"})));
        assert_eq!(l.weight, 700);
        l.read(&map(json!({"font_weight": 50})));
        assert_eq!(l.weight, 100);
        l.read(&map(json!({"font_weight": 999})));
        assert_eq!(l.weight, 900);
        l.read(&map(json!({"font_weight": "odd"})));
        assert_eq!(l.weight, 900);
    }

    #[test]
    fn read_bools_and_cursor() {
        let mut l = TextLook::default();
        l.read(&map(json!({"bold_bright": true, "text_blink": false, "cursor_colour": " #ff0000 "})));
        assert!(l.bold_bright);
        assert!(!l.text_blink);
        assert_eq!(l.cursor_colour.as_str(), "#ff0000");
        l.read(&map(json!({"bold_bright": "yes", "text_blink": 0, "cursor_colour": 5})));
        assert!(l.bold_bright);
        assert!(!l.text_blink);
        assert_eq!(l.cursor_colour.as_str(), "#ff0000");
    }

    #[test]
    fn order_all_sources() {
        let mut look = TextLook::default();
        look.colours = "nord".to_string();
        look.colours_light = "solarized".to_string();
        let known = |id: &str| matches!(id, "nord" | "solarized" | "dracula" | "gruvbox");
        assert_eq!(order(Some("dracula"), Some("gruvbox"), Some("nord"), &look, true, &known), ("dracula".to_string(), "preview"));
        assert_eq!(order(Some("unknown"), Some("gruvbox"), Some("nord"), &look, true, &known), ("gruvbox".to_string(), "rule"));
        assert_eq!(order(None, Some("unknown"), Some("nord"), &look, true, &known), ("nord".to_string(), "profile"));
        assert_eq!(order(None, None, Some("unknown"), &look, true, &known), ("solarized".to_string(), "desktop"));
        assert_eq!(order(None, None, None, &look, true, &known), ("solarized".to_string(), "desktop"));
        assert_eq!(order(None, None, None, &look, false, &known), ("nord".to_string(), "config"));
        look.colours = "unknown".to_string();
        assert_eq!(order(None, None, None, &look, false, &known), ("sky".to_string(), "sky"));
    }

    #[test]
    fn order_sky_in_profile_wins_over_config_scheme() {
        let mut look = TextLook::default();
        look.colours = "nord".to_string();
        let known = |id: &str| id == "nord";
        assert_eq!(order(None, None, Some("sky"), &look, false, &known), ("sky".to_string(), "profile"));
    }

    #[test]
    fn ground_css_shape() {
        let (class, rule) = ground_css([0x12, 0x34, 0x56], 0.35);
        assert_eq!(class.as_str(), "vg-123456-35");
        assert_eq!(
            rule.as_str(),
            ".vg-123456-35 { background-color: rgba(18,52,86,0.350); box-shadow: 0 0 0 7px rgba(18,52,86,0.350); border-radius: 1px; }"
        );
    }

    #[test]
    fn sky_palette_lift_keeps_defaults() {
        let mut wrong = Vec::new();
        for name in crate::themes::ORDER {
            let t = crate::themes::get(name);
            let bg = rgb_from_f32(t.bg);
            for i in 1..=6 {
                let c = schemes::parse_hex(t.palette[i]).unwrap_or([0, 0, 0]);
                let lifted = schemes::lift(c, bg, 3.0);
                if lifted != c {
                    wrong.push(format!("{}[{}] {:?} -> {:?}", name, i, c, lifted));
                }
            }
            for i in 8..=14 {
                let c = schemes::parse_hex(t.palette[i]).unwrap_or([0, 0, 0]);
                let lifted = schemes::lift(c, bg, 3.0);
                if lifted != c {
                    wrong.push(format!("{}[{}] {:?} -> {:?}", name, i, c, lifted));
                }
            }
        }
        assert!(wrong.is_empty(), "lift changed: {:?}", wrong);
    }

    #[test]
    fn with_contrast_rule() {
        let sky = ("sky".to_string(), "sky");
        assert_eq!(
            with_contrast(sky.clone(), Some("clear-dark")),
            ("clear-dark".to_string(), "contrast")
        );
        assert_eq!(with_contrast(sky.clone(), None), sky);
        let config = ("sky".to_string(), "config");
        assert_eq!(with_contrast(config.clone(), Some("clear-dark")), config);
        let rule = ("nord".to_string(), "rule");
        assert_eq!(with_contrast(rule.clone(), Some("clear-dark")), rule);
    }

    #[test]
    fn selection_text_contrast() {
        let mut wrong = Vec::new();
        let accent = schemes::parse_hex("#ff9f7a").unwrap_or([0, 0, 0]);
        let text = selection_text("#ff9f7a");
        let r = schemes::ratio(text, accent);
        if r < 4.5 {
            wrong.push(format!("#ff9f7a ratio {:.2}", r));
        }
        for name in crate::themes::ORDER {
            let t = crate::themes::get(name);
            let a = match schemes::parse_hex(t.accent) {
                Some(c) => c,
                None => continue,
            };
            let text = selection_text(t.accent);
            let r = schemes::ratio(text, a);
            if r < 4.5 {
                wrong.push(format!("{} accent {} ratio {:.2}", name, t.accent, r));
            }
        }
        assert!(wrong.is_empty(), "low contrast: {:?}", wrong);
    }

    #[test]
    fn font_family_weight_size() {
        let mut look = TextLook::default();
        look.fallback = vec!["Noto Sans".to_string(), "DejaVu Sans".to_string()];
        look.weight = 600;
        let d = Dress::new(&look);
        let base = pango::FontDescription::from_string("Monospace 11");
        let f = d.font(&base);
        assert_eq!(f.family().map(|s| s.to_string()).unwrap_or_default(), "Monospace,Noto Sans,DejaVu Sans");
        assert_eq!(f.weight(), pango::Weight::Semibold);
    }
}
