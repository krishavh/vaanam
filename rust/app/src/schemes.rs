use std::sync::OnceLock;

use serde_json::{Map, Value};

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, PartialEq)]
pub struct Scheme {
    pub id: String,
    pub name: String,
    pub source: String,
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Option<Rgb>,
    pub palette: [Rgb; 16],
    pub ground: Option<f32>,
}

impl Scheme {
    pub fn light(&self) -> bool {
        luminance(self.bg) > luminance(self.fg)
    }
}

const TABLE: &str = r#"vaanam-night|Vaanam Night|Vaanam|-|#e9edf5 #0d111b #ffd9a8|#1a2030 #ff7b86 #7fdca6 #ffcf86 #7fb2ff #c6a5ff #6fd6e6 #cfd7e6 #76829a #ff9ca4 #a2ecc0 #ffdfa9 #a4caff #dac3ff #9ce9f4 #f7f9ff
rice-flour|Rice Flour|Vaanam|-|#33261f #fbf6ee #b4462f|#33261f #b02a30 #3d6b1f #8a5a00 #2f5a9e #8a3a76 #1f6b6b #e6dccd #7a6a5e #962028 #325a18 #744b00 #264c88 #742f63 #185a5a #f6efe2
palm-leaf|Palm Leaf|Vaanam|-|#3a2d14 #efe2c0 #8a3a10|#3a2d14 #9c2a1c #45600f #7a4f00 #2a4f86 #7c3464 #1c5f5c #d8c79c #6d5c3a #862214 #395009 #664200 #224272 #682a54 #164f4c #e6d7b0
clear-dark|Clear Dark|Vaanam, high contrast|0.90|#ffffff #000000 #ffff00|#1c1c1c #ff8080 #70f070 #ffff60 #80b8ff #ff90ff #60f0ff #e6e6e6 #a0a0a0 #ffa0a0 #a0ffa0 #ffffa0 #a8d0ff #ffb4ff #a0f8ff #ffffff
clear-light|Clear Light|Vaanam, high contrast|1.0|#000000 #ffffff #0000c0|#000000 #a00000 #005800 #6a4400 #0030b0 #800080 #005060 #d0d0d0 #505050 #8a0000 #004800 #583800 #002890 #680068 #004450 #f0f0f0
colour-safe-dark|Colour Safe Dark|Vaanam, for red-green blindness|-|#f0f0f0 #12141a #f0e442|#23262e #ff8a4c #35c99b #f0e442 #62b6f0 #e08fc0 #8fd8f0 #dcdcdc #8a8f9a #ffa877 #6fdcb8 #f6ee88 #93ccf6 #ecb3d4 #b4e6f6 #ffffff
colour-safe-light|Colour Safe Light|Vaanam, for red-green blindness|-|#1a1a1a #fbfbf8 #0072b2|#1a1a1a #a84300 #00664b #6b5f00 #005a8e #8f3a6b #1f6378 #d4d4d0 #62625e #8f3900 #00563f #5a5000 #004c78 #7a2f5a #174f60 #f0f0ec
production|Production (red ground)|Vaanam|0.80|#ffecea #3a0a0e #ffcf4a|#551a1e #ff9a94 #a8dc9a #ffd27a #a8c4ff #f0b0e0 #94dcdc #f0d8d4 #c09490 #ffb4ae #c0ecb4 #ffe0a0 #c4d8ff #f8c8ec #b4ecec #fff8f6
dracula|Dracula|Dracula Theme, MIT|-|#f8f8f2 #282a36 #f8f8f2|#21222c #ff5555 #50fa7b #f1fa8c #bd93f9 #ff79c6 #8be9fd #f8f8f2 #6272a4 #ff6e6e #69ff94 #ffffa5 #d6acff #ff92df #a4ffff #ffffff
nord|Nord|Sven Greb, MIT|-|#d8dee9 #2e3440 #d8dee9|#3b4252 #bf616a #a3be8c #ebcb8b #81a1c1 #b48ead #88c0d0 #e5e9f0 #4c566a #bf616a #a3be8c #ebcb8b #81a1c1 #b48ead #8fbcbb #eceff4
solarized-dark|Solarized Dark|Ethan Schoonover, MIT|-|#839496 #002b36 #93a1a1|#073642 #dc322f #859900 #b58900 #268bd2 #d33682 #2aa198 #eee8d5 #002b36 #cb4b16 #586e75 #657b83 #839496 #6c71c4 #93a1a1 #fdf6e3
solarized-light|Solarized Light|Ethan Schoonover, MIT|-|#657b83 #fdf6e3 #657b83|#073642 #dc322f #859900 #b58900 #268bd2 #d33682 #2aa198 #eee8d5 #002b36 #cb4b16 #586e75 #657b83 #839496 #6c71c4 #93a1a1 #fdf6e3
gruvbox-dark|Gruvbox Dark|Pavel Pertsev, MIT|-|#ebdbb2 #282828 #ebdbb2|#282828 #cc241d #98971a #d79921 #458588 #b16286 #689d6a #a89984 #928374 #fb4934 #b8bb26 #fabd2f #83a598 #d3869b #8ec07c #ebdbb2
gruvbox-light|Gruvbox Light|Pavel Pertsev, MIT|-|#3c3836 #fbf1c7 #3c3836|#fbf1c7 #cc241d #98971a #d79921 #458588 #b16286 #689d6a #7c6f64 #928374 #9d0006 #79740e #b57614 #076678 #8f3f71 #427b58 #3c3836
catppuccin-mocha|Catppuccin Mocha|Catppuccin, MIT|-|#cdd6f4 #1e1e2e #cdd6f4|#45475a #f38ba8 #a6e3a1 #f9e2af #89b4fa #f5c2e7 #94e2d5 #bac2de #585b70 #f38ba8 #a6e3a1 #f9e2af #89b4fa #f5c2e7 #94e2d5 #a6adc8
catppuccin-latte|Catppuccin Latte|Catppuccin, MIT|-|#4c4f69 #eff1f5 #4c4f69|#5c5f77 #d20f39 #40a02b #df8e1d #1e66f5 #ea76cb #179299 #acb0be #6c6f85 #d20f39 #40a02b #df8e1d #1e66f5 #ea76cb #179299 #bcc0cc
tokyo-night|Tokyo Night|enkia, MIT|-|#c0caf5 #1a1b26 #c0caf5|#414868 #f7768e #9ece6a #e0af68 #7aa2f7 #bb9af7 #7dcfff #a9b1d6 #414868 #f7768e #9ece6a #e0af68 #7aa2f7 #bb9af7 #7dcfff #c0caf5
rose-pine|Rose Pine|Rose Pine, MIT|-|#e0def4 #191724 #e0def4|#26233a #eb6f92 #9ccfd8 #f6c177 #31748f #c4a7e7 #ebbcba #e0def4 #6e6a86 #eb6f92 #9ccfd8 #f6c177 #31748f #c4a7e7 #ebbcba #e0def4
rose-pine-dawn|Rose Pine Dawn|Rose Pine, MIT|-|#575279 #faf4ed #575279|#f2e9e1 #b4637a #56949f #ea9d34 #286983 #907aa9 #d7827e #575279 #9893a5 #b4637a #56949f #ea9d34 #286983 #907aa9 #d7827e #575279
everforest-dark|Everforest Dark|Sainnhe Park, MIT|-|#d3c6aa #2d353b #d3c6aa|#4b565c #e67e80 #a7c080 #dbbc7f #7fbbb3 #d699b6 #83c092 #d3c6aa #859289 #e67e80 #a7c080 #dbbc7f #7fbbb3 #d699b6 #83c092 #dfddc8
everforest-light|Everforest Light|Sainnhe Park, MIT|-|#5c6a72 #fdf6e3 #5c6a72|#5c6a72 #f85552 #8da101 #dfa000 #3a94c5 #df69ba #35a77c #dfddc8 #939f91 #f85552 #8da101 #dfa000 #3a94c5 #df69ba #35a77c #d3c6aa
kanagawa|Kanagawa|Tommaso Laurenzi, MIT|-|#dcd7ba #1f1f28 #dcd7ba|#090618 #c34043 #76946a #c0a36e #7e9cd8 #957fb8 #6a9589 #dcd7ba #727169 #e82424 #98bb6c #e6c384 #7fb4ca #938aa9 #7aa89f #c8c093
one-dark|One Dark|GitHub Atom, MIT|-|#abb2bf #1e2127 #528bff|#000000 #e06c75 #98c379 #d19a66 #61afef #c678dd #56b6c2 #abb2bf #5c6370 #e06c75 #98c379 #d19a66 #61afef #c678dd #56b6c2 #fffefe
one-light|One Light|GitHub Atom, MIT|-|#2a2b32 #f8f8f8 #2a2b32|#000000 #da3e39 #41933e #855504 #315eee #930092 #0e6fad #8e8f96 #2a2b32 #da3e39 #41933e #855504 #315eee #930092 #0e6fad #fffefe
selenized-dark|Selenized Dark|Jan Warchol, MIT|-|#adbcbc #103c48 #adbcbc|#103c48 #fa5750 #75b938 #dbb32d #4695f7 #f275be #41c7b9 #adbcbc #184956 #ff665c #84c747 #ebc13d #58a3ff #ff84cd #53d6c7 #cad8d9
selenized-light|Selenized Light|Jan Warchol, MIT|-|#53676d #fbf3db #53676d|#fbf3db #d2212d #489100 #ad8900 #0072d4 #ca4898 #009c8f #53676d #ece3cc #cc1729 #428b00 #a78300 #006dce #c44392 #00978a #3a4d53
ayu-dark|Ayu Dark|Ike Ku, MIT|-|#b3b1ad #0a0e14 #e6b450|#0a0e14 #ff3333 #c2d94c #ff8f40 #59c2ff #ffee99 #95e6cb #b3b1ad #4d5566 #ff3333 #c2d94c #ff8f40 #59c2ff #ffee99 #95e6cb #b3b1ad
night-owl|Night Owl|Sarah Drasner, MIT|-|#d6deeb #011627 #d6deeb|#011627 #ef5350 #22da6e #addb67 #82aaff #c792ea #21c7a8 #ffffff #575656 #ef5350 #22da6e #ffeb95 #82aaff #c792ea #7fdbca #ffffff"#;

static BUILTIN: OnceLock<Vec<Scheme>> = OnceLock::new();

pub fn builtin() -> &'static [Scheme] {
    BUILTIN.get_or_init(|| parse_table(TABLE)).as_slice()
}

fn parse_table(text: &str) -> Vec<Scheme> {
    text.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Scheme> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split('|');
    let id = parts.next()?.trim();
    let name = parts.next()?.trim();
    let source = parts.next()?.trim();
    let ground_text = parts.next()?.trim();
    let colours_text = parts.next()?;
    let palette_text = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    let ground = if ground_text == "-" {
        None
    } else {
        Some(ground_text.parse::<f32>().ok()?)
    };

    let mut colours = colours_text.split_whitespace();
    let fg = parse_hex(colours.next()?)?;
    let bg = parse_hex(colours.next()?)?;
    let cursor = parse_hex(colours.next()?)?;
    if colours.next().is_some() {
        return None;
    }

    let mut palette = [[0u8; 3]; 16];
    let mut count = 0usize;
    for token in palette_text.split_whitespace() {
        if count >= 16 {
            return None;
        }
        palette[count] = parse_hex(token)?;
        count += 1;
    }
    if count != 16 {
        return None;
    }

    Some(Scheme {
        id: id.to_string(),
        name: name.to_string(),
        source: source.to_string(),
        fg,
        bg,
        cursor: Some(cursor),
        palette,
        ground,
    })
}

pub fn find<'a>(id: &str, own: &'a [Scheme]) -> Option<&'a Scheme> {
    let want = slug(id);
    if let Some(s) = own.iter().find(|s| slug(&s.id) == want) {
        return Some(s);
    }
    builtin().iter().find(|s| slug(&s.id) == want)
}

pub fn slug(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut out = String::new();
    let mut pending_sep = false;

    for ch in lower.chars() {
        let mapped = match ch {
            'é' | 'è' | 'ê' => Some('e'),
            c if c.is_ascii_alphanumeric() => Some(c),
            _ => None,
        };
        match mapped {
            Some(c) => {
                if pending_sep && !out.is_empty() {
                    out.push('-');
                }
                pending_sep = false;
                out.push(c);
            }
            None => {
                pending_sep = true;
            }
        }
    }

    if out.len() > 60 {
        out.truncate(60);
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "scheme".to_string()
    } else {
        out
    }
}

pub fn parse_hex(s: &str) -> Option<Rgb> {
    let mut t = s.trim();
    loop {
        let next = t.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace());
        if next == t {
            break;
        }
        t = next;
    }

    if let Some(rest) = t.strip_prefix('#') {
        t = rest;
    } else if let Some(rest) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        t = rest;
    }

    let bytes = t.as_bytes();
    if !bytes.iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    match bytes.len() {
        3 => {
            let r = hex_val(bytes[0])?;
            let g = hex_val(bytes[1])?;
            let b = hex_val(bytes[2])?;
            Some([r * 17, g * 17, b * 17])
        }
        6 => {
            let r = hex_val(bytes[0])? * 16 + hex_val(bytes[1])?;
            let g = hex_val(bytes[2])? * 16 + hex_val(bytes[3])?;
            let b = hex_val(bytes[4])? * 16 + hex_val(bytes[5])?;
            Some([r, g, b])
        }
        8 => {
            let r = hex_val(bytes[0])? * 16 + hex_val(bytes[1])?;
            let g = hex_val(bytes[2])? * 16 + hex_val(bytes[3])?;
            let b = hex_val(bytes[4])? * 16 + hex_val(bytes[5])?;
            Some([r, g, b])
        }
        _ => None,
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn to_json(s: &Scheme) -> String {
    let mut map = Map::new();
    map.insert("name".to_string(), Value::String(s.name.clone()));
    map.insert("source".to_string(), Value::String(s.source.clone()));
    map.insert("foreground".to_string(), Value::String(hex(s.fg)));
    map.insert("background".to_string(), Value::String(hex(s.bg)));
    if let Some(cursor) = s.cursor {
        map.insert("cursor".to_string(), Value::String(hex(cursor)));
    }
    if let Some(ground) = s.ground {
        if let Some(n) = serde_json::Number::from_f64(ground as f64) {
            map.insert("ground".to_string(), Value::Number(n));
        }
    }
    let palette = s.palette.iter().map(|c| Value::String(hex(*c))).collect();
    map.insert("palette".to_string(), Value::Array(palette));

    match serde_json::to_string_pretty(&Value::Object(map)) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("schemes: to_json: {err}");
            String::new()
        }
    }
}

pub fn from_json(text: &str) -> Option<Scheme> {
    let value: Value = serde_json::from_str(text).ok()?;
    let obj = value.as_object()?;

    let name = clean_text(obj.get("name")?.as_str()?);
    let source = clean_text(
        obj.get("source")
            .and_then(|v| v.as_str())
            .unwrap_or("your file"),
    );
    let fg = parse_hex(obj.get("foreground")?.as_str()?)?;
    let bg = parse_hex(obj.get("background")?.as_str()?)?;

    let cursor = match obj.get("cursor") {
        None => None,
        Some(v) if v.is_null() => None,
        Some(v) => Some(parse_hex(v.as_str()?)?),
    };

    let ground = match obj.get("ground") {
        None => None,
        Some(v) if v.is_null() => None,
        Some(v) => Some(v.as_f64()?.clamp(0.0, 1.0) as f32),
    };

    let palette_values = obj.get("palette")?.as_array()?;
    if palette_values.len() != 16 {
        return None;
    }
    let mut palette = [[0u8; 3]; 16];
    for (i, v) in palette_values.iter().enumerate() {
        palette[i] = parse_hex(v.as_str()?)?;
    }

    Some(Scheme {
        id: slug(&name),
        name,
        source,
        fg,
        bg,
        cursor,
        palette,
        ground,
    })
}

fn clean_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(60).collect()
}

pub fn luminance(c: Rgb) -> f64 {
    fn channel(v: u8) -> f64 {
        let x = v as f64 / 255.0;
        if x <= 0.03928 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
}

pub fn ratio(a: Rgb, b: Rgb) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let mut out = [0u8; 3];
    for i in 0..3 {
        let v = a[i] as f64 + (b[i] as f64 - a[i] as f64) * t;
        out[i] = v.round().clamp(0.0, 255.0) as u8;
    }
    out
}

pub fn lift(c: Rgb, ground: Rgb, want: f64) -> Rgb {
    if ratio(c, ground) >= want {
        return c;
    }

    let white = [255u8, 255, 255];
    let black = [0u8, 0, 0];
    let target = if ratio(white, ground) >= ratio(black, ground) {
        white
    } else {
        black
    };

    if ratio(target, ground) < want {
        return target;
    }

    let mut lo = 0.0f64;
    let mut hi = 1.0f64;
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if ratio(mix(c, target, mid), ground) >= want {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(c, target, hi)
}

pub fn on(ground: Rgb) -> Rgb {
    let dark = [5u8, 6, 10];
    let white = [255u8, 255, 255];
    if ratio(dark, ground) >= ratio(white, ground) {
        dark
    } else {
        white
    }
}

pub const SKY_LOW: Rgb = [0, 0, 0];
// As bright as the brightest 5 % of the skies.
pub const SKY_HIGH: Rgb = [142, 142, 142];

pub fn worst(fg: Rgb, bg: Rgb, alpha: f32) -> f64 {
    let a = alpha as f64;
    let low = ratio(fg, mix(SKY_LOW, bg, a));
    let high = ratio(fg, mix(SKY_HIGH, bg, a));
    low.min(high)
}

fn ground_for(fg: Rgb, bg: Rgb, wish: Option<f32>) -> f32 {
    if let Some(g) = wish {
        return g;
    }

    let full = ratio(fg, bg);
    let want_low = (0.92 * full).min(7.0);
    let want_high = (0.92 * full).min(4.5);
    let light = luminance(bg) > luminance(fg);
    let min_step = if light { 18 } else { 7 };
    for step in min_step..=20 {
        let alpha = step as f64 * 0.05;
        let low = ratio(fg, mix(SKY_LOW, bg, alpha));
        let high = ratio(fg, mix(SKY_HIGH, bg, alpha));
        if low >= want_low && high >= want_high {
            return alpha as f32;
        }
    }
    1.0
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dressed {
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    pub cursor_text: Rgb,
    pub palette: [Rgb; 16],
    pub ground: f32,
    pub worst: f64,
}

pub fn dress(s: &Scheme, ground: Option<f32>, min_contrast: f64) -> Dressed {
    let want = min_contrast.clamp(1.0, 7.0);
    let fg = if want > 1.0 {
        lift(s.fg, s.bg, want.max(4.5))
    } else {
        s.fg
    };

    let mut g = ground.unwrap_or_else(|| ground_for(fg, s.bg, s.ground));
    g = g.clamp(0.0, 1.0);
    if luminance(s.bg) > luminance(fg) {
        g = g.max(0.60);
    }

    let mut palette = s.palette;
    if want > 1.0 {
        for i in [1usize, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14] {
            palette[i] = lift(s.palette[i], s.bg, want);
        }
        if s.light() {
            let white_want = want.min(2.2);
            palette[7] = lift(s.palette[7], s.bg, white_want);
            palette[15] = lift(s.palette[15], s.bg, white_want);
        }
    }

    let cursor = lift(s.cursor.unwrap_or(fg), s.bg, want.max(2.0));
    let cursor_text = on(cursor);
    let worst_value = worst(fg, s.bg, g);

    Dressed {
        fg,
        bg: s.bg,
        cursor,
        cursor_text,
        palette,
        ground: g,
        worst: worst_value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn table_parses_and_is_consistent() {
        let all = builtin();
        let mut errors = Vec::new();
        if all.len() != 28 {
            errors.push(format!("expected 28 schemes, got {}", all.len()));
        }

        let mut seen = HashSet::new();
        for s in all {
            if !seen.insert(s.id.clone()) {
                errors.push(format!("duplicate id: {}", s.id));
            }
            if s.id != slug(&s.id) {
                errors.push(format!("id is not slug: {}", s.id));
            }
            if s.palette.len() != 16 {
                errors.push(format!("palette size wrong: {}", s.id));
            }
        }

        let light_count = all.iter().filter(|s| s.light()).count();
        if light_count < 9 {
            errors.push(format!("expected at least 9 light schemes, got {light_count}"));
        }
        if light_count == all.len() {
            errors.push("expected at least one dark scheme".to_string());
        }

        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(find("Gruvbox Dark", &[]).map(|s| s.id.as_str()), Some("gruvbox-dark"));
    }

    #[test]
    fn own_scheme_wins() {
        let mut own = builtin()[0].clone();
        own.id = "gruvbox-dark".to_string();
        own.name = "Own Gruvbox".to_string();
        let own = [own];
        let found = find("gruvbox-dark", &own);
        assert_eq!(found.map(|s| s.name.as_str()), Some("Own Gruvbox"));
    }

    #[test]
    fn every_builtin_dresses_well() {
        let mut errors = Vec::new();
        for s in builtin() {
            let d = dress(s, None, 3.0);
            if d.worst < 4.0 {
                errors.push(format!("{}: worst {:.3}", s.id, d.worst));
            }
            let fg_ratio = ratio(d.fg, s.bg);
            if fg_ratio < 4.45 {
                errors.push(format!("{}: fg ratio {:.3}", s.id, fg_ratio));
            }
            if d.ground < 0.35 {
                errors.push(format!("{}: ground {:.3}", s.id, d.ground));
            }
            if s.light() && d.ground < 0.90 {
                errors.push(format!("{}: light ground {:.3}", s.id, d.ground));
            }
            for i in [1usize, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14] {
                let r = ratio(d.palette[i], s.bg);
                if r < 2.99 {
                    errors.push(format!("{}: palette {i} ratio {:.3}", s.id, r));
                }
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn light_scheme_white_text_is_visible() {
        let mut errors = Vec::new();
        for s in builtin() {
            if !s.light() {
                continue;
            }
            let d = dress(s, None, 3.0);
            for i in [7usize, 15] {
                let r = ratio(d.palette[i], s.bg);
                if r < 2.15 {
                    errors.push(format!("{}: palette {i} ratio {:.3}", s.id, r));
                }
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn ground_rules() {
        let production = find("production", &[]).expect("production scheme");
        let d = dress(production, None, 3.0);
        assert!((d.ground - 0.80).abs() < 0.001);

        let light = find("gruvbox-light", &[]).expect("gruvbox-light scheme");
        let d = dress(light, Some(0.1), 3.0);
        assert!((d.ground - 0.60).abs() < 0.001);

        let expected = [
            ("vaanam-night", 0.35),
            ("nord", 0.50),
            ("gruvbox-dark", 0.45),
            ("rice-flour", 0.90),
            ("clear-light", 1.0),
            ("solarized-light", 1.0),
        ];
        let mut errors = Vec::new();
        for (id, want) in expected {
            let s = find(id, &[]).expect("scheme");
            let d = dress(s, None, 3.0);
            if (d.ground - want).abs() > 0.051 {
                errors.push(format!("{id}: ground {:.3}, want {:.3}", d.ground, want));
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn contrast_math() {
        let black = [0u8, 0, 0];
        let white = [255u8, 255, 255];
        assert!((ratio(black, white) - 21.0).abs() < 0.01);
        assert!((ratio(white, black) - 21.0).abs() < 0.01);
        assert!((ratio(black, black) - 1.0).abs() < 0.0001);

        let good = [200u8, 200, 200];
        assert_eq!(lift(good, black, 2.0), good);

        let lifted = lift([40u8, 40, 40], black, 4.5);
        assert!(ratio(lifted, black) >= 4.4);

        let impossible = lift([40u8, 40, 40], [128u8, 128, 128], 21.0);
        assert!(impossible == [255u8, 255, 255] || impossible == [0u8, 0, 0]);
    }

    #[test]
    fn parse_hex_forms_and_bad_input() {
        assert_eq!(parse_hex("#ff0000"), Some([255, 0, 0]));
        assert_eq!(parse_hex("ff0000"), Some([255, 0, 0]));
        assert_eq!(parse_hex("#f00"), Some([255, 0, 0]));
        assert_eq!(parse_hex("0xff0000"), Some([255, 0, 0]));
        assert_eq!(parse_hex("#ff000080"), Some([255, 0, 0]));
        assert_eq!(parse_hex("  \"#00ff00\"  "), Some([0, 255, 0]));
        assert_eq!(parse_hex("#gg0000"), None);
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("தமிழ்"), None);
        assert_eq!(parse_hex("😀"), None);
        let long = "a".repeat(100_000);
        assert_eq!(parse_hex(&long), None);
    }

    #[test]
    fn slug_rules() {
        assert_eq!(slug("Rosé Pine"), "rose-pine");
        assert_eq!(slug("  A  B!! "), "a-b");
        assert_eq!(slug("தமிழ்"), "scheme");
        let long = "a".repeat(100);
        assert_eq!(slug(&long).len(), 60);
        assert_eq!(slug(""), "scheme");
    }

    #[test]
    fn json_round_trip_and_rejects_bad() {
        let s = find("gruvbox-dark", &[]).expect("gruvbox-dark scheme");
        let text = to_json(s);
        let back = from_json(&text).expect("round trip");
        assert_eq!(back.name, s.name);
        assert_eq!(back.source, s.source);
        assert_eq!(back.fg, s.fg);
        assert_eq!(back.bg, s.bg);
        assert_eq!(back.cursor, s.cursor);
        assert_eq!(back.palette, s.palette);
        assert_eq!(back.ground, s.ground);

        let mut value: Value = serde_json::from_str(&text).expect("json value");
        let obj = value.as_object_mut().expect("object");
        let palette = obj.get_mut("palette").and_then(|v| v.as_array_mut()).expect("palette");
        palette.pop();
        assert!(from_json(&value.to_string()).is_none());

        let mut bad = value.clone();
        if let Some(obj) = bad.as_object_mut() {
            obj.insert("foreground".to_string(), Value::String("#zzzzzz".to_string()));
        }
        assert!(from_json(&bad.to_string()).is_none());

        assert!(from_json("not json").is_none());
        assert!(from_json("[1,2,3]").is_none());
    }
}
