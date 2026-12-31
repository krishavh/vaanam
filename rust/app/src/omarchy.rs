//! Omarchy (Arch Linux + Hyprland): the colours of its current theme as a sky.
//!
//! Vaanam only reads what Omarchy writes when the theme changes:
//!   ~/.local/state/omarchy/current/theme/colors.toml     Omarchy 4
//!   ~/.config/omarchy/current/theme/colors.toml          Omarchy 3
//! The names in that file and their fallbacks follow `omarchy-theme-color`, so a theme looks in Vaanam as it
//! does in the other terminals. This file is pure except for `here`, `load` and the cells at the end.
//! The window side is in omarchyglue.rs, `vaanam --omarchy on|off` in omarchysetup.rs.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::themes::Theme;

/// The name of the sky that follows the Omarchy theme.
pub const SKY: &str = "omarchy";

type Rgb = [f32; 3];

/// The colours of one theme, all as `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub light: bool,
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub accent: String,
    pub selection_background: String,
    pub selection_foreground: String,
    pub ansi: [String; 16],
}

/// How the shaders draw with a palette. A dark theme gets light laid on its ground. On a light theme the
/// same drawing takes light away from the paper, as ink does: `layer` turns each colour into what it takes.
pub struct Look {
    pub ground: Rgb,
    pub paper: bool,
    pub powder: [Rgb; 6],
    pub ink: Rgb,
    pub accent: Rgb,
    pub selection: (&'static str, &'static str),
}

pub struct Live {
    pub palette: Palette,
    pub theme: Theme,
    pub look: Look,
}

// ------------------------------------------------------------------ colors.toml

/// `key = "value"` lines; comments, tables and lines without `=` are skipped.
pub fn parse_colors(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key: String = key.chars().filter(|c| !matches!(c, '"' | '\'' | ' ')).collect();
        let value = value.trim();
        let value = match value.find(['"', '\'']) {
            Some(i) => value[i + 1..].split(['"', '\'']).next().unwrap_or(""),
            None => value,
        };
        if !key.is_empty() && !value.is_empty() {
            out.insert(key, value.to_string());
        }
    }
    out
}

/// `#RRGGBB`, `#RRGGBBAA`, `#RGB` or the same without `#` as `#rrggbb`. None for anything else.
fn hex(value: &str) -> Option<String> {
    let h = value.trim().trim_start_matches('#').to_ascii_lowercase();
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 | 8 => Some(format!("#{}", &h[..6])),
        3 => Some(h.chars().fold("#".to_string(), |s, c| s + &format!("{c}{c}"))),
        _ => None,
    }
}

/// The palette of a parsed colors.toml. `light_file` = the theme has a file `light.mode` (older themes).
/// None when the file has no background or no foreground: then it is not a theme we can use.
pub fn resolve(raw: &HashMap<String, String>, light_file: bool) -> Option<Palette> {
    let get = |names: &[&str]| names.iter().find_map(|n| raw.get(*n).and_then(|v| hex(v)));

    let background = get(&["background", "bg", "color0"])?;
    let foreground = get(&["foreground", "fg", "color7"])?;
    let bright_foreground = get(&["bright_foreground", "bright_fg", "color15"]).unwrap_or_else(|| foreground.clone());
    let muted = get(&["muted", "color8", "dark_foreground", "dark_fg"]).unwrap_or_else(|| foreground.clone());

    let normal = |names: &[&str]| get(names).unwrap_or_else(|| foreground.clone());
    let red = normal(&["red", "color1"]);
    let green = normal(&["green", "color2"]);
    let yellow = normal(&["yellow", "color3"]);
    let blue = normal(&["blue", "color4"]);
    let magenta = normal(&["magenta", "color5", "purple"]);
    let cyan = normal(&["cyan", "color6"]);
    let bright = |names: &[&str], base: &str| get(names).unwrap_or_else(|| mix(base, "#ffffff", 0.2));

    let selection_background = get(&["selection_background", "selection", "color8"]).unwrap_or_else(|| muted.clone());
    let selection_foreground = get(&["selection_foreground"]).unwrap_or_else(|| bright_foreground.clone());
    let light = match raw.get("mode").or_else(|| raw.get("theme_type")).map(String::as_str) {
        Some("light") => true,
        Some("dark") => false,
        _ => light_file || rgb(&background).iter().sum::<f32>() > 1.5,
    };

    Some(Palette {
        light,
        cursor: bright_foreground.clone(),
        accent: get(&["accent"]).unwrap_or_else(|| blue.clone()),
        selection_background,
        selection_foreground,
        ansi: [
            background.clone(),
            red.clone(),
            green.clone(),
            yellow.clone(),
            blue.clone(),
            magenta.clone(),
            cyan.clone(),
            foreground.clone(),
            muted,
            bright(&["bright_red", "color9"], &red),
            bright(&["bright_green", "color10"], &green),
            bright(&["bright_yellow", "color11"], &yellow),
            bright(&["bright_blue", "color12"], &blue),
            bright(&["bright_magenta", "color13", "bright_purple"], &magenta),
            bright(&["bright_cyan", "color14"], &cyan),
            bright_foreground,
        ],
        background,
        foreground,
    })
}

fn rgb(hex: &str) -> Rgb {
    crate::themes::hex_rgb(hex)
}

fn mix(a: &str, b: &str, t: f32) -> String {
    let (a, b) = (rgb(a), rgb(b));
    let c = |i: usize| ((a[i] * (1.0 - t) + b[i] * t) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2))
}

/// A colour as the shaders add it: itself on a dark ground, what it takes away on paper.
pub fn layer(colour: Rgb, ground: Rgb, paper: bool) -> Rgb {
    if !paper {
        return colour;
    }
    std::array::from_fn(|i| (1.0 - colour[i] / ground[i].max(0.01)).clamp(0.0, 1.0))
}

// ------------------------------------------------------------------ the sky

/// `Theme` holds `&'static str` because the other skies are constants. A followed theme lives as long as the
/// program: under 1 KB for each theme change.
fn keep(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

pub fn live_from(p: &Palette) -> Live {
    let ground = rgb(&p.background);
    let lay = |hex: &str| layer(rgb(hex), ground, p.light);
    let look = Look {
        ground,
        paper: p.light,
        // The six powders of a kolam: turmeric, kumkum, lotus, peacock, leaf, dusk.
        powder: [3, 1, 5, 6, 2, 4].map(|i: usize| lay(&p.ansi[i])),
        ink: lay(&p.foreground),
        accent: lay(&p.accent),
        selection: (keep(&p.selection_background), keep(&p.selection_foreground)),
    };
    let theme = Theme {
        name: SKY,
        shader: "kolam@theme",
        c1: lay(&p.ansi[3]),
        c2: look.accent,
        c3: look.ink,
        bg: ground,
        fg: keep(&p.foreground),
        cursor: keep(&p.cursor),
        accent: keep(&p.accent),
        palette: std::array::from_fn(|i| keep(&p.ansi[i])),
        dim: 0.14,
        glass: 0.48,
        own_fireball: false,
    };
    Live { palette: p.clone(), theme, look }
}

/// The panels of Vaanam are drawn for a night sky: dark glass, white lines, light text. This puts them on the
/// ground of the theme, with its text colour, and makes their corners square, as Omarchy's own panels are.
/// Accents and other colours stay.
pub fn tone_css(css: &str, p: &Palette) -> String {
    let corners = regex::Regex::new(r"border-radius: *[1-9][0-9]+px").expect("pattern");
    let css = corners.replace_all(css, "border-radius: 0");
    let (bg, fg) = (rgb255(&p.background), rgb255(&p.foreground));
    let mut out = String::with_capacity(css.len() + 64);
    let mut rest: &str = &css;
    while let Some(i) = rest.find(['#', 'r']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some((n, [r, g, b], alpha)) = read_rgba(rest) {
            let near_white = r.min(g).min(b) >= 230;
            let near_black = r.max(g).max(b) <= 32;
            if near_white && alpha > 0.0 {
                out.push_str(&format!("rgba({},{},{},{})", fg[0], fg[1], fg[2], alpha));
            } else if near_black && alpha >= 0.7 {
                out.push_str(&format!("rgb({},{},{})", bg[0], bg[1], bg[2]));
            } else if near_black && p.light {
                out.push_str(&format!("rgba({},{},{},{:.2})", fg[0], fg[1], fg[2], alpha * 0.2));
            } else {
                out.push_str(&rest[..n]);
            }
            rest = &rest[n..];
        } else if TEXT.iter().any(|t| rest.starts_with(t)) {
            out.push_str(&p.foreground);
            rest = &rest[7..];
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The text colours that the panels use.
const TEXT: [&str; 5] = ["#e6edf7", "#e8ecf4", "#d8deea", "#e6e6e6", "#ffffff"];

fn rgb255(hex: &str) -> [u8; 3] {
    rgb(hex).map(|v| (v * 255.0).round() as u8)
}

/// `rgba(r, g, b, a)` at the start of `s`: its length, the colour, the alpha.
fn read_rgba(s: &str) -> Option<(usize, [u8; 3], f32)> {
    let body = s.strip_prefix("rgba(")?;
    let end = body.find(')')?;
    let v: Vec<f32> = body[..end].split(',').filter_map(|x| x.trim().parse().ok()).collect();
    match v[..] {
        [r, g, b, a] => Some((end + 6, [r as u8, g as u8, b as u8], a)),
        _ => None,
    }
}

// ------------------------------------------------------------------ where it is

/// The folders where Omarchy keeps the current theme, newest version first.
pub fn current_dirs(home: &Path) -> [PathBuf; 2] {
    [home.join(".local/state/omarchy/current"), home.join(".config/omarchy/current")]
}

/// The folder of the two that is in use. For a moment of each switch there is no `theme` in it, but the name stays.
pub fn current_dir(home: &Path) -> Option<PathBuf> {
    current_dirs(home).into_iter().find(|d| d.join("theme.name").is_file() || d.join("theme/colors.toml").is_file())
}

pub fn read_palette(current: &Path) -> Option<Palette> {
    let theme = current.join("theme");
    let text = std::fs::read_to_string(theme.join("colors.toml")).ok()?;
    resolve(&parse_colors(&text), theme.join("light.mode").exists())
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// True on a desktop with an Omarchy theme. `VAANAM_OMARCHY=0` says no.
pub fn here() -> bool {
    thread_local!(static HERE: Cell<Option<bool>> = const { Cell::new(None) });
    HERE.with(|h| {
        h.get().unwrap_or_else(|| {
            let off = std::env::var_os("VAANAM_OMARCHY").is_some_and(|v| v == "0");
            let yes = !off && !crate::os::is_mac() && current_dir(&home()).is_some();
            h.set(Some(yes));
            yes
        })
    })
}

/// A window manager that draws the borders and places the windows itself (value of XDG_CURRENT_DESKTOP).
pub fn tiled_desktop(current_desktop: &str) -> bool {
    current_desktop
        .split(':')
        .any(|d| matches!(d.to_ascii_lowercase().as_str(), "hyprland" | "sway" | "niri" | "river"))
}

// ------------------------------------------------------------------ defaults on Omarchy

/// What a terminal of Omarchy looks like before the user changes something: its theme, its font, a block that
/// does not blink, no panel, no row of buttons, no trembling, no question at Super+W. The user's own config goes on top.
pub fn defaults(c: &mut crate::config::Config) {
    if cfg!(test) || !here() {
        return;
    }
    c.theme = SKY.to_string();
    c.font = font();
    c.cursor_shape = "block".to_string();
    c.cursor_blink = false;
    c.hud = false;
    c.top_row = "tabs".to_string();
    c.confirm_close = false;
}

/// The monospace font of the system in the size that the other terminal uses. `omarchy display text size` sets
/// that size and the text scaling of GTK together; GTK scales our text too, so the size here is the one before.
fn font() -> String {
    let family = MONO.with_borrow(|m| m.clone()).unwrap_or_else(|| "monospace".to_string());
    let size = other_font_size(&home()).unwrap_or(9.0) / text_scaling().unwrap_or(1.0);
    format!("{} {}", family, (size * 10.0).round() / 10.0)
}

fn text_scaling() -> Option<f64> {
    use gtk4::{gio, prelude::SettingsExt};
    const ID: &str = "org.gnome.desktop.interface";
    // Settings::new ends the program when the schema is missing, so look first.
    gio::SettingsSchemaSource::default()?.lookup(ID, true)?;
    Some(gio::Settings::new(ID).double("text-scaling-factor")).filter(|f| (0.3..=4.0).contains(f))
}

fn other_font_size(home: &Path) -> Option<f64> {
    let list = std::fs::read_to_string(home.join(".config/xdg-terminals.list")).unwrap_or_default();
    let file = list.lines().find_map(|id| match id.trim() {
        "com.mitchellh.ghostty.desktop" => Some("ghostty/config"),
        "kitty.desktop" => Some("kitty/kitty.conf"),
        "Alacritty.desktop" => Some("alacritty/alacritty.toml"),
        "foot.desktop" => Some("foot/foot.ini"),
        _ => None,
    });
    font_size_in(&std::fs::read_to_string(home.join(".config").join(file.unwrap_or("foot/foot.ini"))).ok()?)
}

/// The font size in the config of foot, Ghostty, kitty or Alacritty.
fn font_size_in(text: &str) -> Option<f64> {
    let line = regex::Regex::new(r"(?m)^[ \t]*(?:font[-_]size[ \t=]+|font=[^\n]*?:size=|size[ \t]*=[ \t]*)([0-9]+(?:\.[0-9]+)?)").ok()?;
    line.captures(text)?[1].parse().ok().filter(|s| (4.0..=72.0).contains(s))
}

/// Ask fontconfig for the monospace font after `omarchy font set`: the font map of this program still has the
/// old answer. True when it is another font than before.
pub async fn read_font() -> bool {
    use gtk4::gio;
    let args = ["fc-match", "-f", "%{family}", "monospace"].map(std::ffi::OsStr::new);
    let Ok(p) = gio::Subprocess::newv(&args, gio::SubprocessFlags::STDOUT_PIPE) else {
        return false;
    };
    let Ok((Some(out), _)) = p.communicate_utf8_future(None).await else {
        return false;
    };
    let family = out.split(',').next().unwrap_or("").trim().to_string();
    !family.is_empty() && MONO.replace(Some(family.clone())).as_deref() != Some(&family)
}

// ------------------------------------------------------------------ the theme now

thread_local! {
    static LIVE: Cell<Option<&'static Live>> = const { Cell::new(None) };
    static SHOWN: Cell<bool> = const { Cell::new(false) };
    static MONO: RefCell<Option<String>> = const { RefCell::new(None) };
    static SHEETS: RefCell<Vec<(gtk4::glib::WeakRef<gtk4::CssProvider>, String)>> = const { RefCell::new(Vec::new()) };
}

/// Read the theme from disk. True when its colours are other ones than before.
pub fn load() -> bool {
    let Some(p) = current_dir(&home()).and_then(|d| read_palette(&d)) else {
        return false;
    };
    if LIVE.get().is_some_and(|l| l.palette == p) {
        return false;
    }
    LIVE.set(Some(Box::leak(Box::new(live_from(&p)))));
    true
}

/// The followed theme, when there is one.
pub fn live() -> Option<&'static Live> {
    if LIVE.get().is_none() && here() {
        load();
    }
    LIVE.get()
}

/// The colours for the shaders when `theme` is the followed one.
pub fn look(theme: &Theme) -> Option<&'static Look> {
    if theme.name == SKY {
        live().map(|l| &l.look)
    } else {
        None
    }
}

/// What the window draws in white on a sky: on a light theme that is the text colour.
pub fn white() -> [f64; 3] {
    match LIVE.get() {
        Some(l) if SHOWN.get() && l.look.paper => rgb(l.theme.fg).map(f64::from),
        _ => [1.0; 3],
    }
}

/// Load `css` into `provider`, in the colours of the theme while it is followed. The text is kept, so that
/// `show` can colour every panel again.
pub fn style(provider: &gtk4::CssProvider, css: &str) {
    use gtk4::glib::prelude::ObjectExt;
    SHEETS.with_borrow_mut(|sheets| {
        sheets.retain(|(p, _)| p.upgrade().is_some_and(|p| p != *provider));
        sheets.push((provider.downgrade(), css.to_string()));
    });
    provider.load_from_string(&crate::calm::tune(&toned(css)));
}

/// Load every kept sheet once more, in the colours of the theme and the calm settings.
pub fn again() {
    let sheets = SHEETS.with_borrow(|s| s.clone());
    for (provider, css) in sheets {
        if let Some(p) = provider.upgrade() {
            p.load_from_string(&crate::calm::tune(&toned(&css)));
        }
    }
}

fn toned(css: &str) -> String {
    match LIVE.get() {
        Some(l) if SHOWN.get() => tone_css(css, &l.palette),
        _ => css.to_string(),
    }
}

/// Say which sky is on screen now, and colour the panels for it.
pub fn show(theme: &Theme) {
    let on = theme.name == SKY;
    if !on && !SHOWN.get() {
        return;
    }
    SHOWN.set(on);
    let sheets = SHEETS.with_borrow(|s| s.clone());
    for (provider, css) in sheets {
        if let Some(p) = provider.upgrade() {
            p.load_from_string(&crate::calm::tune(&toned(&css)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Three real forms of the file (colour values of the themes of Omarchy, MIT).
    const TOKYO_NIGHT: &str = r##"mode = "dark"

accent = "#7aa2f7"
selection = "#292e42"
muted = "#414868"

splash_accent = "#a8cd76"

background = "#1a1b26"
dark_background = "#13141c"

foreground = "#a9b1d6"
bright_foreground = "#c0caf5"

red = "#f7768e"
yellow = "#e0af68"
green = "#9ece6a"
cyan = "#449dab"
blue = "#7aa2f7"
magenta = "#ad8ee6"

bright_red = "#ff7a93"
bright_yellow = "#ff9e64"
bright_green = "#b9f27c"
bright_cyan = "#0db9d7"
bright_blue = "#7da6ff"
bright_magenta = "#bb9af7"
"##;
    const FLEXOKI_LIGHT: &str = r##"mode = "light"
accent = "#205EA6"
selection = "#CECDC3"
muted = "#B7B5AC"
background = "#FFFCF0"
foreground = "#100F0F"
bright_foreground = "#100F0F"
red = "#D14D41"
yellow = "#D0A215"
green = "#879A39"
cyan = "#3AA99F"
blue = "#205EA6"
magenta = "#CE5D97"
"##;
    // The older form: ANSI names only.
    const OLD_FORM: &str = r##"accent = "#7aa2f7"
foreground = "#a9b1d6"
background = "#1a1b26"
selection_foreground = "#c0caf5"
selection_background = "#7aa2f7"

color0 = "#32344a"
color1 = "#f7768e"
color2 = "#9ece6a"
color3 = "#e0af68"
color4 = "#7aa2f7"
color5 = "#ad8ee6"
color6 = "#449dab"
color7 = "#787c99"
color8 = "#444b6a"
color9 = "#ff7a93"
color15 = "#acb0d0"
"##;

    fn palette(text: &str) -> Palette {
        resolve(&parse_colors(text), false).expect("palette")
    }

    #[test]
    fn tokyo_night_as_in_the_other_terminals() {
        // The same lines as the foot, kitty and ghostty templates of Omarchy.
        let p = palette(TOKYO_NIGHT);
        assert!(!p.light);
        assert_eq!(p.background, "#1a1b26");
        assert_eq!(p.cursor, "#c0caf5");
        assert_eq!(p.ansi[0], p.background);
        assert_eq!(p.ansi[1], "#f7768e");
        assert_eq!(p.ansi[7], p.foreground);
        assert_eq!(p.ansi[8], "#414868");
        assert_eq!(p.ansi[14], "#0db9d7");
        assert_eq!(p.ansi[15], "#c0caf5");
        assert_eq!((p.selection_background.as_str(), p.selection_foreground.as_str()), ("#292e42", "#c0caf5"));
    }

    #[test]
    fn old_form_and_missing_bright_colours() {
        let p = palette(OLD_FORM);
        assert_eq!(p.ansi[0], "#1a1b26", "color0 is the background, as Omarchy does it");
        assert_eq!(p.ansi[7], "#a9b1d6");
        assert_eq!(p.ansi[9], "#ff7a93");
        assert_eq!(p.ansi[10], mix("#9ece6a", "#ffffff", 0.2));
        assert_eq!(p.selection_background, "#7aa2f7");
        assert!(!p.light);
    }

    #[test]
    fn light_theme_by_mode_by_file_and_by_brightness() {
        assert!(palette(FLEXOKI_LIGHT).light);
        let raw = parse_colors("background = '#606060'\nforeground = '#000000'\n");
        assert!(resolve(&raw, true).unwrap().light, "file light.mode");
        assert!(!resolve(&raw, false).unwrap().light);
        let raw = parse_colors("background = '#909090'\nforeground = '#000000'\n");
        assert!(resolve(&raw, false).unwrap().light, "brighter than the middle");
        let raw = parse_colors("background = '#707070'\nforeground = '#ffffff'\nmode = 'dark'\n");
        assert!(!resolve(&raw, true).unwrap().light, "mode wins");
    }

    #[test]
    fn odd_files() {
        assert!(resolve(&parse_colors(""), false).is_none());
        assert!(resolve(&parse_colors("background = \"red\"\nforeground = \"#fff\""), false).is_none());
        let raw = parse_colors("# note = \"#000000\"\n[table]\n a = \"1\" # x\nb=2\r\n  'c' = '#ABC'\nd =\n");
        assert_eq!(raw.len(), 3);
        assert_eq!(raw["a"], "1");
        assert_eq!(raw["b"], "2");
        assert_eq!(hex(&raw["c"]).unwrap(), "#aabbcc");
        assert_eq!(hex("#11223344").unwrap(), "#112233");
        assert!(hex("rgba(1,2,3)").is_none());
        assert!(hex("#ஆஆ").is_none());
    }

    #[test]
    fn ink_takes_light_away_from_paper() {
        let paper = [1.0, 0.98, 0.94];
        for c in [[0.0, 0.0, 0.0], [0.82, 0.30, 0.25], [1.0, 0.98, 0.94]] {
            let l = layer(c, paper, true);
            for i in 0..3 {
                // The last pass of post.frag: ground * (1 - light).
                assert!((paper[i] * (1.0 - l[i]) - c[i]).abs() < 0.001);
            }
        }
        assert_eq!(layer([0.2, 0.3, 0.4], paper, false), [0.2, 0.3, 0.4]);
    }

    #[test]
    fn sky_has_the_exact_ground_and_colours() {
        let live = live_from(&palette(TOKYO_NIGHT));
        assert_eq!(live.theme.name, SKY);
        assert_eq!(live.theme.palette[4], "#7aa2f7");
        assert_eq!(live.look.powder[0], rgb("#e0af68"));
        assert_eq!(live.look.ground, rgb("#1a1b26"));
        assert!(!live.look.paper);
        assert!(live_from(&palette(FLEXOKI_LIGHT)).look.paper);
    }

    #[test]
    fn panels_take_ground_and_text_of_the_theme() {
        let p = palette(FLEXOKI_LIGHT);
        let css = ".a { background-color: rgba(8, 11, 20, 0.92); color: #e6edf7; border: 1px solid rgba(255,255,255,0.10); }\n\
                   .b { border-radius: 14px; color: #7fe0c0; box-shadow: 0 0 9px rgba(0,0,0,0.45); background: rgba(94,234,212,0.5); }";
        let t = tone_css(css, &p);
        assert_eq!(
            t,
            ".a { background-color: rgb(255,252,240); color: #100f0f; border: 1px solid rgba(16,15,15,0.1); }\n\
             .b { border-radius: 0; color: #7fe0c0; box-shadow: 0 0 9px rgba(16,15,15,0.09); background: rgba(94,234,212,0.5); }"
        );
        assert_eq!(tone_css("rgba(1,2", &p), "rgba(1,2");
        assert_eq!(tone_css("தமிழ் #e6edf7", &p), "தமிழ் #100f0f");
    }

    #[test]
    fn current_theme_of_both_versions() {
        let home = std::env::temp_dir().join(format!("vaanam-omarchy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert!(current_dir(&home).is_none());
        for (dir, text) in [(".config/omarchy/current", OLD_FORM), (".local/state/omarchy/current", FLEXOKI_LIGHT)] {
            let theme = home.join(dir).join("theme");
            std::fs::create_dir_all(&theme).unwrap();
            std::fs::write(theme.join("colors.toml"), text).unwrap();
            assert_eq!(current_dir(&home), Some(home.join(dir)));
            assert_eq!(read_palette(&home.join(dir)), Some(palette(text)));
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn font_size_of_the_four_terminals() {
        // The lines as Omarchy ships them.
        assert_eq!(font_size_in("term=xterm-256color\nfont=JetBrainsMono Nerd Font:size=9\npad=14x14\n"), Some(9.0));
        assert_eq!(font_size_in("font-family = \"JetBrainsMono Nerd Font\"\nfont-size = 10.5\n"), Some(10.5));
        assert_eq!(font_size_in("# font_size 12\nfont_size 11\n"), Some(11.0));
        assert_eq!(font_size_in("[font]\nnormal = { family = \"X\" }\nsize = 12\n"), Some(12.0));
        assert_eq!(font_size_in("# font_size 12\n"), None);
        assert_eq!(font_size_in("font-size = 900"), None);
    }

    #[test]
    fn desktops_that_tile() {
        assert!(tiled_desktop("Hyprland"));
        assert!(tiled_desktop("sway:wlroots"));
        assert!(!tiled_desktop("ubuntu:GNOME"));
        assert!(!tiled_desktop(""));
    }
}
