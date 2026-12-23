//! postcard.rs: a beautiful picture of one command (parser + GtkSnapshot drawing).
//!
//! The window gives the text and a texture of the sky; this file parses the
//! coloured text into runs, trims it, measures it with pango and builds a GSK
//! render node. No display is needed for the pure helpers.

use gtk4::gdk;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::pango;
use gtk4::prelude::*;
use gtk4::Snapshot;

#[allow(dead_code)] // the window calls this in the next step
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub text: String,
    pub fg: Option<[f64; 3]>,
    pub bg: Option<[f64; 3]>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub dim: bool,
}

#[allow(dead_code)] // the window calls this in the next step
pub type Line = Vec<Run>;

#[allow(dead_code)] // the window calls this in the next step
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub command: String,
    pub lines: Vec<Line>,
    pub footer: String,
    pub failed: bool,
    pub fg: [f64; 3],
    pub accent: [f64; 3],
    pub font: String,
    pub palette_bg: [f64; 3],
}

#[allow(dead_code)] // the window calls this in the next step
const MARGIN: f32 = 64.0;
#[allow(dead_code)] // the window calls this in the next step
const PANEL_RADIUS: f32 = 18.0;
#[allow(dead_code)] // the window calls this in the next step
const PANEL_PAD_X: f32 = 28.0;
#[allow(dead_code)] // the window calls this in the next step
const PANEL_PAD_TOP: f32 = 22.0;
#[allow(dead_code)] // the window calls this in the next step
const PANEL_PAD_BOTTOM: f32 = 24.0;
#[allow(dead_code)] // the window calls this in the next step
const TOP_ROW_H: f32 = 18.0;
#[allow(dead_code)] // the window calls this in the next step
const COMMAND_SIZE: f32 = 15.0;
#[allow(dead_code)] // the window calls this in the next step
const OUTPUT_SIZE: f32 = 13.0;
#[allow(dead_code)] // the window calls this in the next step
const OUTPUT_LINE_H: f32 = 13.0 * 1.45;
#[allow(dead_code)] // the window calls this in the next step
const FOOTER_SIZE: f32 = 11.0;
#[allow(dead_code)] // the window calls this in the next step
const MIN_TEXT_W: f32 = 640.0;
#[allow(dead_code)] // the window calls this in the next step
const MAX_TEXT_W: f32 = 1500.0;
#[allow(dead_code)] // the window calls this in the next step
const FAILED_RGB: [f64; 3] = [1.0, 0.4196, 0.4980]; // #ff6b7f

// ---- pure helpers -------------------------------------------------------

#[allow(dead_code)] // the window calls this in the next step
fn hex_rgb(hex: &str) -> Option<[f64; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()? as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).ok()? as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).ok()? as f64 / 255.0;
    Some([r, g, b])
}

#[allow(dead_code)] // the window calls this in the next step
fn mix_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] * (1.0 - t) + b[0] * t,
        a[1] * (1.0 - t) + b[1] * t,
        a[2] * (1.0 - t) + b[2] * t,
    ]
}

#[allow(dead_code)] // the window calls this in the next step
fn rgba(rgb: [f64; 3], alpha: f64) -> gdk::RGBA {
    gdk::RGBA::new(
        rgb[0].clamp(0.0, 1.0) as f32,
        rgb[1].clamp(0.0, 1.0) as f32,
        rgb[2].clamp(0.0, 1.0) as f32,
        alpha.clamp(0.0, 1.0) as f32,
    )
}

#[allow(dead_code)] // the window calls this in the next step
fn rgb16(rgb: [f64; 3]) -> (u16, u16, u16) {
    (
        (rgb[0].clamp(0.0, 1.0) * 65535.0).round() as u16,
        (rgb[1].clamp(0.0, 1.0) * 65535.0).round() as u16,
        (rgb[2].clamp(0.0, 1.0) * 65535.0).round() as u16,
    )
}

#[allow(dead_code)] // the window calls this in the next step
fn cover_rect(img_w: f32, img_h: f32, dst_w: f32, dst_h: f32) -> (f32, f32, f32, f32) {
    if img_w <= 0.0 || img_h <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 {
        return (0.0, 0.0, dst_w.max(0.0), dst_h.max(0.0));
    }
    let scale = (dst_w / img_w).max(dst_h / img_h);
    let w = img_w * scale;
    let h = img_h * scale;
    ((dst_w - w) / 2.0, (dst_h - h) / 2.0, w, h)
}

#[allow(dead_code)] // the window calls this in the next step
fn panel_rect(text_w: f32, text_h: f32) -> (f32, f32, f32, f32) {
    let w = text_w + PANEL_PAD_X * 2.0;
    let h = text_h + PANEL_PAD_TOP + PANEL_PAD_BOTTOM;
    (MARGIN, MARGIN, w, h)
}

#[allow(dead_code)] // the window calls this in the next step
fn cut_line_by_cols(line: &Line, max_cols: usize) -> Line {
    if max_cols == 0 {
        return Vec::new();
    }
    let total: usize = line.iter().map(|r| r.text.chars().count()).sum();
    if total <= max_cols {
        return line.clone();
    }
    let keep = max_cols.saturating_sub(1);
    let mut out: Line = Vec::new();
    let mut used = 0usize;
    for r in line {
        if used >= keep {
            break;
        }
        let mut s = String::new();
        for ch in r.text.chars() {
            if used >= keep {
                break;
            }
            s.push(ch);
            used += 1;
        }
        if !s.is_empty() {
            let mut nr = r.clone();
            nr.text = s;
            out.push(nr);
        }
    }
    let mut ell = Run {
        text: "\u{2026}".to_string(),
        fg: None,
        bg: None,
        bold: false,
        italic: false,
        underline: false,
        dim: false,
    };
    if let Some(last) = out.last() {
        ell.fg = last.fg;
        ell.bg = last.bg;
        ell.bold = last.bold;
        ell.italic = last.italic;
        ell.underline = last.underline;
        ell.dim = last.dim;
    }
    out.push(ell);
    out
}

#[allow(dead_code)] // the window calls this in the next step
fn expand_tabs_line(line: &Line) -> Line {
    let mut out: Line = Vec::new();
    let mut col = 0usize;
    for r in line {
        let mut s = String::new();
        for ch in r.text.chars() {
            if ch == '\t' {
                let n = 8 - (col % 8);
                for _ in 0..n {
                    s.push(' ');
                }
                col += n;
            } else {
                s.push(ch);
                col += 1;
            }
        }
        if !s.is_empty() {
            let mut nr = r.clone();
            nr.text = s;
            out.push(nr);
        }
    }
    out
}

#[allow(dead_code)] // the window calls this in the next step
fn trim_trailing_spaces(line: &mut Line) {
    while let Some(last) = line.last_mut() {
        let trimmed = last.text.trim_end_matches(' ').to_string();
        if trimmed.is_empty() {
            line.pop();
        } else {
            last.text = trimmed;
            break;
        }
    }
}

#[allow(dead_code)] // the window calls this in the next step
fn line_is_blank(line: &Line) -> bool {
    line.iter().all(|r| r.text.trim().is_empty())
}

#[allow(dead_code)] // the window calls this in the next step
fn separator_line(n: usize) -> Line {
    vec![Run {
        text: format!("\u{00b7} \u{00b7} \u{00b7}  {} lines  \u{00b7} \u{00b7} \u{00b7}", n),
        fg: None,
        bg: None,
        bold: false,
        italic: false,
        underline: false,
        dim: true,
    }]
}

#[allow(dead_code)] // the window calls this in the next step
pub fn trim(lines: Vec<Line>, max: usize) -> Vec<Line> {
    let mut out: Vec<Line> = lines
        .into_iter()
        .map(|l| {
            let mut l = expand_tabs_line(&l);
            trim_trailing_spaces(&mut l);
            l
        })
        .collect();
    while out.last().map(|l| line_is_blank(l)).unwrap_or(false) {
        out.pop();
    }
    if out.len() <= max {
        return out;
    }
    if max <= 11 {
        out.truncate(max);
        return out;
    }
    let first = max.saturating_sub(12);
    let last = 11usize;
    if first + last >= out.len() {
        out.truncate(max);
        return out;
    }
    let omitted = out.len() - first - last;
    let mut res: Vec<Line> = Vec::with_capacity(max);
    res.extend(out.iter().take(first).cloned());
    res.push(separator_line(omitted));
    res.extend(out.iter().skip(out.len() - last).cloned());
    res
}

#[allow(dead_code)] // the window calls this in the next step
pub fn file_name(command: &str, stamp: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in command.chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            slug.push(c);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    let stamp_clean: String = stamp
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let stamp_clean = if stamp_clean.is_empty() {
        "0000-00-00-0000".to_string()
    } else {
        stamp_clean
    };
    let mut name = if slug.is_empty() {
        format!("vaanam-{}.png", stamp_clean)
    } else {
        format!("vaanam-{}-{}.png", slug, stamp_clean)
    };
    if name.len() > 60 {
        let keep = 60usize.saturating_sub(7 + 1 + stamp_clean.len() + 4);
        let mut cut = String::new();
        for ch in slug.chars().take(keep) {
            cut.push(ch);
        }
        while cut.ends_with('-') {
            cut.pop();
        }
        name = if cut.is_empty() {
            format!("vaanam-{}.png", stamp_clean)
        } else {
            format!("vaanam-{}-{}.png", cut, stamp_clean)
        };
    }
    name
}

#[allow(dead_code)] // the window calls this in the next step
pub fn risky(card: &Card) -> bool {
    if crate::history::is_secret_line(&card.command) {
        return true;
    }
    for line in &card.lines {
        let text: String = line.iter().map(|r| r.text.as_str()).collect();
        if crate::history::is_secret_line(&text) {
            return true;
        }
    }
    false
}

// ---- HTML parser --------------------------------------------------------

#[allow(dead_code)] // the window calls this in the next step
fn decode_entity(s: &str) -> Option<(char, usize)> {
    if !s.starts_with('&') {
        return None;
    }
    let semi = s.find(';')?;
    let body = &s[1..semi];
    let ch = match body {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "nbsp" => ' ',
        "apos" => '\'',
        _ => {
            if let Some(rest) = body.strip_prefix("#x").or_else(|| body.strip_prefix("#X")) {
                u32::from_str_radix(rest, 16).ok().and_then(char::from_u32)?
            } else if let Some(rest) = body.strip_prefix('#') {
                rest.parse::<u32>().ok().and_then(char::from_u32)?
            } else {
                return None;
            }
        }
    };
    Some((ch, semi + 1))
}

#[allow(dead_code)] // the window calls this in the next step
fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            return Some(i);
        }
    }
    None
}

#[allow(dead_code)] // the window calls this in the next step
fn parse_color_attr(tag: &str) -> Option<[f64; 3]> {
    let lower = tag.to_ascii_lowercase();
    let idx = lower.find("color=")?;
    let rest = &tag[idx + 6..];
    let rest = rest.trim_start();
    let (quote, rest) = if let Some(r) = rest.strip_prefix('"') {
        ('"', r)
    } else if let Some(r) = rest.strip_prefix('\'') {
        ('\'', r)
    } else {
        (' ', rest)
    };
    let end = if quote == ' ' {
        rest.find(|c: char| c.is_ascii_whitespace() || c == '>').unwrap_or(rest.len())
    } else {
        rest.find(quote).unwrap_or(rest.len())
    };
    hex_rgb(&rest[..end])
}

#[allow(dead_code)] // the window calls this in the next step
fn parse_bg_style(tag: &str) -> Option<[f64; 3]> {
    let lower = tag.to_ascii_lowercase();
    let idx = lower.find("background-color")?;
    let rest = &tag[idx + "background-color".len()..];
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ':');
    let rest = rest.trim_start();
    let (quote, rest) = if let Some(r) = rest.strip_prefix('"') {
        ('"', r)
    } else if let Some(r) = rest.strip_prefix('\'') {
        ('\'', r)
    } else {
        (' ', rest)
    };
    let end = if quote == ' ' {
        rest.find(|c: char| c.is_ascii_whitespace() || c == ';' || c == '"' || c == '\'').unwrap_or(rest.len())
    } else {
        rest.find(quote).unwrap_or(rest.len())
    };
    hex_rgb(&rest[..end])
}

#[allow(dead_code)] // the window calls this in the next step
fn tag_name(tag: &str) -> String {
    let t = tag.trim();
    let t = t.strip_prefix('/').unwrap_or(t);
    let end = t
        .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
        .unwrap_or(t.len());
    t[..end].to_ascii_lowercase()
}

#[allow(dead_code)] // the window calls this in the next step
fn push_run(cur: &mut Line, run: Run) {
    if let Some(last) = cur.last_mut() {
        if last.fg == run.fg
            && last.bg == run.bg
            && last.bold == run.bold
            && last.italic == run.italic
            && last.underline == run.underline
            && last.dim == run.dim
        {
            last.text.push_str(&run.text);
            return;
        }
    }
    cur.push(run);
}

#[allow(dead_code)] // the window calls this in the next step
pub fn parse_html(html: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Line = Vec::new();
    let mut fg: Option<[f64; 3]> = None;
    let mut bg: Option<[f64; 3]> = None;
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut dim = false;
    let mut stack: Vec<(Option<[f64; 3]>, Option<[f64; 3]>, bool, bool, bool, bool)> = Vec::new();
    let mut text = String::new();
    let mut i = 0usize;
    while i < html.len() {
        let ch = html[i..].chars().next().unwrap();
        if ch == '<' {
            if !text.is_empty() {
                push_run(
                    &mut cur,
                    Run {
                        text: std::mem::take(&mut text),
                        fg,
                        bg,
                        bold,
                        italic,
                        underline,
                        dim,
                    },
                );
            }
            let rest = &html[i + 1..];
            if let Some(end) = find_tag_end(rest) {
                let tag = &rest[..end];
                let name = tag_name(tag);
                let closing = tag.trim_start().starts_with('/');
                if closing {
                    match name.as_str() {
                        "font" | "span" => {
                            if let Some((pfg, pbg, pb, pi, pu, pd)) = stack.pop() {
                                fg = pfg;
                                bg = pbg;
                                bold = pb;
                                italic = pi;
                                underline = pu;
                                dim = pd;
                            }
                        }
                        "b" => bold = false,
                        "i" => italic = false,
                        "u" => underline = false,
                        "strike" | "blink" => {}
                        _ => {}
                    }
                } else {
                    match name.as_str() {
                        "font" => {
                            stack.push((fg, bg, bold, italic, underline, dim));
                            if let Some(c) = parse_color_attr(tag) {
                                fg = Some(c);
                            }
                        }
                        "span" => {
                            stack.push((fg, bg, bold, italic, underline, dim));
                            if let Some(c) = parse_bg_style(tag) {
                                bg = Some(c);
                            }
                        }
                        "b" => bold = true,
                        "i" => italic = true,
                        "u" => underline = true,
                        "strike" | "blink" => {}
                        _ => {}
                    }
                }
                i += 1 + end + 1;
                continue;
            }
        }
        if ch == '&' {
            if let Some((decoded, used)) = decode_entity(&html[i..]) {
                text.push(decoded);
                i += used;
                continue;
            }
        }
        if ch == '\n' {
            if !text.is_empty() {
                push_run(
                    &mut cur,
                    Run {
                        text: std::mem::take(&mut text),
                        fg,
                        bg,
                        bold,
                        italic,
                        underline,
                        dim,
                    },
                );
            }
            lines.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        if ch == '\r' {
            i += 1;
            continue;
        }
        text.push(ch);
        i += ch.len_utf8();
    }
    if !text.is_empty() {
        push_run(
            &mut cur,
            Run {
                text,
                fg,
                bg,
                bold,
                italic,
                underline,
                dim,
            },
        );
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

// ---- pango helpers ------------------------------------------------------

#[allow(dead_code)] // the window calls this in the next step
fn font_desc(family: &str, size: f32) -> pango::FontDescription {
    let mut d = pango::FontDescription::from_string(family);
    d.set_size((size * pango::SCALE as f32) as i32);
    d
}

#[allow(dead_code)] // the window calls this in the next step
fn make_layout(ctx: &pango::Context, family: &str, size: f32, line: &Line) -> pango::Layout {
    let layout = pango::Layout::new(ctx);
    layout.set_font_description(Some(&font_desc(family, size)));
    let attrs = pango::AttrList::new();
    let mut offset = 0usize;
    let mut plain = String::new();
    for r in line {
        let start = offset;
        plain.push_str(&r.text);
        offset += r.text.len();
        let end = offset;
        if let Some(c) = r.fg {
            let (cr, cg, cb) = rgb16(c);
            let mut a = pango::AttrColor::new_foreground(cr, cg, cb);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
        if let Some(c) = r.bg {
            let (cr, cg, cb) = rgb16(c);
            let mut a = pango::AttrColor::new_background(cr, cg, cb);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
        if r.bold {
            let mut a = pango::AttrInt::new_weight(pango::Weight::Bold);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
        if r.italic {
            let mut a = pango::AttrInt::new_style(pango::Style::Italic);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
        if r.underline {
            let mut a = pango::AttrInt::new_underline(pango::Underline::Single);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
        if r.dim {
            let mut a = pango::AttrInt::new_foreground_alpha(0x8c00);
            a.set_start_index(start as u32);
            a.set_end_index(end as u32);
            attrs.insert(a);
        }
    }
    layout.set_text(&plain);
    layout.set_attributes(Some(&attrs));
    layout
}

#[allow(dead_code)] // the window calls this in the next step
fn measure_line(ctx: &pango::Context, family: &str, size: f32, line: &Line) -> (i32, i32) {
    let layout = make_layout(ctx, family, size, line);
    layout.pixel_size()
}

#[allow(dead_code)] // the window calls this in the next step
fn measure_text(ctx: &pango::Context, family: &str, size: f32, text: &str) -> (i32, i32) {
    let layout = pango::Layout::new(ctx);
    layout.set_font_description(Some(&font_desc(family, size)));
    layout.set_text(text);
    layout.pixel_size()
}

#[allow(dead_code)] // the window calls this in the next step
fn draw_line(
    snapshot: &Snapshot,
    ctx: &pango::Context,
    family: &str,
    size: f32,
    line: &Line,
    x: f32,
    y: f32,
    default_fg: [f64; 3],
) {
    let layout = make_layout(ctx, family, size, line);
    snapshot.save();
    snapshot.translate(&graphene::Point::new(x, y));
    snapshot.append_layout(&layout, &rgba(default_fg, 1.0));
    snapshot.restore();
}

#[allow(dead_code)] // the window calls this in the next step
fn draw_sky(snapshot: &Snapshot, sky: &gdk::Texture, w: f32, h: f32) {
    let (x, y, sw, sh) = cover_rect(sky.width() as f32, sky.height() as f32, w, h);
    let rect = graphene::Rect::new(x, y, sw, sh);
    snapshot.append_scaled_texture(sky, gsk::ScalingFilter::Trilinear, &rect);
}

#[allow(dead_code)] // the window calls this in the next step
fn draw_vignette(snapshot: &Snapshot, w: f32, h: f32) {
    let bounds = graphene::Rect::new(0.0, 0.0, w, h);
    let center = graphene::Point::new(w / 2.0, h / 2.0);
    let stops = [
        gsk::ColorStop::new(0.0, gdk::RGBA::new(0.0, 0.0, 0.0, 0.0)),
        gsk::ColorStop::new(1.0, gdk::RGBA::new(0.0, 0.0, 0.0, 0.45)),
    ];
    snapshot.append_radial_gradient(&bounds, &center, w * 0.75, h * 0.75, 0.0, 1.0, &stops);
}

#[allow(dead_code)] // the window calls this in the next step
pub fn node(
    card: &Card,
    sky: Option<&gdk::Texture>,
    ctx: &pango::Context,
    scale: f32,
) -> Option<(gsk::RenderNode, i32, i32)> {
    let scale = scale.max(0.25);
    let mut max_w = 0i32;
    for line in &card.lines {
        let (w, _) = measure_line(ctx, &card.font, OUTPUT_SIZE, line);
        if w > max_w {
            max_w = w;
        }
    }
    let (cmd_w, _) = measure_text(ctx, &card.font, COMMAND_SIZE, &card.command);
    if cmd_w + 26 > max_w {
        max_w = cmd_w + 26;
    }
    let text_w = (max_w as f32).clamp(MIN_TEXT_W, MAX_TEXT_W);
    let max_cols = {
        let (mw, _) = measure_text(ctx, &card.font, OUTPUT_SIZE, "M");
        if mw <= 0 {
            80
        } else {
            (text_w as i32 / mw).max(1) as usize
        }
    };
    let lines: Vec<Line> = card
        .lines
        .iter()
        .map(|l| cut_line_by_cols(l, max_cols))
        .collect();
    let text_h = TOP_ROW_H + 14.0 + COMMAND_SIZE + 12.0 + lines.len() as f32 * OUTPUT_LINE_H;
    let (px, py, pw, ph) = panel_rect(text_w, text_h);
    let logical_w = pw + MARGIN * 2.0;
    let logical_h = ph + MARGIN * 2.0 + FOOTER_SIZE + 18.0;
    let out_w = (logical_w * scale).round() as i32;
    let out_h = (logical_h * scale).round() as i32;
    if out_w <= 0 || out_h <= 0 {
        return None;
    }

    let snapshot = Snapshot::new();
    snapshot.scale(scale, scale);

    // Background.
    if let Some(tex) = sky {
        draw_sky(&snapshot, tex, logical_w, logical_h);
    } else {
        let bounds = graphene::Rect::new(0.0, 0.0, logical_w, logical_h);
        let start = graphene::Point::new(0.0, 0.0);
        let end = graphene::Point::new(logical_w, logical_h);
        let stops = [
            gsk::ColorStop::new(0.0, rgba(card.palette_bg, 1.0)),
            gsk::ColorStop::new(1.0, rgba(mix_rgb(card.palette_bg, card.accent, 0.35), 1.0)),
        ];
        snapshot.append_linear_gradient(&bounds, &start, &end, &stops);
    }
    draw_vignette(&snapshot, logical_w, logical_h);

    // Panel shadow.
    let panel = graphene::Rect::new(px, py, pw, ph);
    let radius = graphene::Size::new(PANEL_RADIUS, PANEL_RADIUS);
    let rounded = gsk::RoundedRect::new(panel, radius, radius, radius, radius);
    snapshot.append_outset_shadow(&rounded, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.55), 0.0, 22.0, 0.0, 60.0);
    snapshot.append_outset_shadow(&rounded, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.40), 0.0, 4.0, 0.0, 12.0);

    // Glass panel.
    snapshot.push_rounded_clip(&rounded);
    if let Some(tex) = sky {
        snapshot.push_blur(28.0);
        draw_sky(&snapshot, tex, logical_w, logical_h);
        snapshot.pop();
    } else {
        let bounds = graphene::Rect::new(px, py, pw, ph);
        snapshot.append_color(&rgba(card.palette_bg, 0.74), &bounds);
    }
    let tint = graphene::Rect::new(px, py, pw, ph);
    snapshot.append_color(&rgba(card.palette_bg, 0.74), &tint);
    snapshot.pop();

    // Border.
    let border = gsk::RoundedRect::new(panel, radius, radius, radius, radius);
    let white = gdk::RGBA::new(1.0, 1.0, 1.0, 0.13);
    snapshot.append_border(&border, &[1.0; 4], &[white; 4]);

    // Top edge highlight.
    let top = graphene::Rect::new(px + PANEL_RADIUS, py, pw - PANEL_RADIUS * 2.0, 1.0);
    let start = graphene::Point::new(top.x(), top.y());
    let end = graphene::Point::new(top.x() + top.width(), top.y());
    let stops = [
        gsk::ColorStop::new(0.0, gdk::RGBA::new(1.0, 1.0, 1.0, 0.0)),
        gsk::ColorStop::new(0.5, gdk::RGBA::new(1.0, 1.0, 1.0, 0.28)),
        gsk::ColorStop::new(1.0, gdk::RGBA::new(1.0, 1.0, 1.0, 0.0)),
    ];
    snapshot.append_linear_gradient(&top, &start, &end, &stops);

    // Dots.
    let dot_y = py + PANEL_PAD_TOP + 5.0;
    let dot_x = px + PANEL_PAD_X + 5.0;
    let dot_colors = [
        rgba(card.accent, 0.70),
        rgba(mix_rgb(card.accent, [1.0, 1.0, 1.0], 0.5), 0.45),
        rgba(card.fg, 0.25),
    ];
    for (i, c) in dot_colors.iter().enumerate() {
        let cx = dot_x + i as f32 * 14.0;
        let r = graphene::Rect::new(cx - 5.0, dot_y - 5.0, 10.0, 10.0);
        let dot_radius = graphene::Size::new(5.0, 5.0);
        let rr = gsk::RoundedRect::new(r, dot_radius, dot_radius, dot_radius, dot_radius);
        snapshot.push_rounded_clip(&rr);
        snapshot.append_color(c, &r);
        snapshot.pop();
    }

    // Command.
    let cmd_y = py + PANEL_PAD_TOP + TOP_ROW_H + 14.0;
    let prompt = if card.failed { FAILED_RGB } else { card.accent };
    let prompt_line = vec![Run {
        text: "\u{276f} ".to_string(),
        fg: Some(prompt),
        bg: None,
        bold: true,
        italic: false,
        underline: false,
        dim: false,
    }];
    draw_line(&snapshot, ctx, &card.font, COMMAND_SIZE, &prompt_line, px + PANEL_PAD_X, cmd_y, card.fg);
    let cmd_line = vec![Run {
        text: card.command.clone(),
        fg: Some(card.fg),
        bg: None,
        bold: true,
        italic: false,
        underline: false,
        dim: false,
    }];
    let (sign_w, _) = measure_line(ctx, &card.font, COMMAND_SIZE, &prompt_line);
    draw_line(&snapshot, ctx, &card.font, COMMAND_SIZE, &cmd_line, px + PANEL_PAD_X + sign_w as f32, cmd_y, card.fg);

    // Output.
    let mut y = cmd_y + COMMAND_SIZE + 12.0;
    for line in &lines {
        draw_line(&snapshot, ctx, &card.font, OUTPUT_SIZE, line, px + PANEL_PAD_X, y, card.fg);
        y += OUTPUT_LINE_H;
    }

    // Footer.
    let footer_y = py + ph + 18.0;
    let footer_line = vec![Run {
        text: card.footer.clone(),
        fg: Some(card.fg),
        bg: None,
        bold: false,
        italic: false,
        underline: false,
        dim: true,
    }];
    let (fw, _) = measure_line(ctx, &card.font, FOOTER_SIZE, &footer_line);
    draw_line(
        &snapshot,
        ctx,
        &card.font,
        FOOTER_SIZE,
        &footer_line,
        (logical_w - fw as f32) / 2.0,
        footer_y,
        card.fg,
    );

    let node = snapshot.to_node()?;
    Some((node, out_w, out_h))
}

// ---- tests --------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Run {
        Run {
            text: text.to_string(),
            fg: None,
            bg: None,
            bold: false,
            italic: false,
            underline: false,
            dim: false,
        }
    }

    #[test]
    fn parse_plain() {
        let v = parse_html("hello\nworld");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0][0].text, "hello");
        assert_eq!(v[1][0].text, "world");
    }

    #[test]
    fn parse_color_and_nested() {
        let v = parse_html("<font color=\"#ff0000\">red <b>bold</b></font>");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0][0].text, "red ");
        assert_eq!(v[0][0].fg, Some([1.0, 0.0, 0.0]));
        assert_eq!(v[0][1].text, "bold");
        assert!(v[0][1].bold);
        assert_eq!(v[0][1].fg, Some([1.0, 0.0, 0.0]));
    }

    #[test]
    fn parse_span_bg() {
        let v = parse_html("<span style=\"background-color:#00ff00\">x</span>");
        assert_eq!(v[0][0].bg, Some([0.0, 1.0, 0.0]));
    }

    #[test]
    fn parse_entities() {
        let v = parse_html("&lt;&gt;&amp;&quot;&nbsp;&#39;&#65;");
        assert_eq!(v[0][0].text, "<>&\" 'A");
    }

    #[test]
    fn parse_unknown_tag_ignored() {
        let v = parse_html("<foo bar=\"1\">ok</foo>");
        assert_eq!(v[0][0].text, "ok");
    }

    #[test]
    fn parse_broken_no_panic() {
        let _ = parse_html("<font color=\"#ff0000");
        let _ = parse_html("a < b > c");
        let _ = parse_html("&#x110000;");
        let _ = parse_html("<span style='background-color:#zzzzzz'>x</span>");
    }

    #[test]
    fn parse_strike_and_blink_ignored() {
        let v = parse_html("<strike>x</strike><blink>y</blink>");
        assert_eq!(v[0][0].text, "xy");
    }

    #[test]
    fn trim_trailing_blank_and_spaces() {
        let lines = vec![vec![run("a  ")], vec![run("b")], vec![run("   ")], vec![run("")]];
        let t = trim(lines, 10);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0][0].text, "a");
        assert_eq!(t[1][0].text, "b");
    }

    #[test]
    fn trim_expands_tabs() {
        let lines = vec![vec![run("a\tb")]];
        let t = trim(lines, 10);
        assert_eq!(t[0][0].text, "a       b");
    }

    #[test]
    fn trim_keeps_max_with_separator() {
        let lines: Vec<Line> = (0..100).map(|i| vec![run(&format!("line {}", i))]).collect();
        let t = trim(lines, 30);
        assert_eq!(t.len(), 30);
        assert!(t[18][0].text.contains("lines"));
        assert!(t[18][0].dim);
        assert_eq!(t[0][0].text, "line 0");
        assert_eq!(t[29][0].text, "line 99");
    }

    #[test]
    fn trim_short_max() {
        let lines: Vec<Line> = (0..20).map(|i| vec![run(&format!("{}", i))]).collect();
        let t = trim(lines, 5);
        assert_eq!(t.len(), 5);
        assert_eq!(t[0][0].text, "0");
        assert_eq!(t[4][0].text, "4");
    }

    #[test]
    fn cut_line_by_cols_short() {
        let l = vec![run("hello")];
        assert_eq!(cut_line_by_cols(&l, 10), l);
    }

    #[test]
    fn cut_line_by_cols_long() {
        let l = vec![run("hello world")];
        let c = cut_line_by_cols(&l, 6);
        let s: String = c.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(s, "hello\u{2026}");
    }

    #[test]
    fn cut_line_by_cols_zero() {
        let l = vec![run("hello")];
        assert!(cut_line_by_cols(&l, 0).is_empty());
    }

    #[test]
    fn cover_rect_cover() {
        let (x, y, w, h) = cover_rect(100.0, 50.0, 200.0, 200.0);
        assert!((w - 400.0).abs() < 1e-6);
        assert!((h - 200.0).abs() < 1e-6);
        assert!((x + 100.0).abs() < 1e-6);
        assert!(y.abs() < 1e-6);
    }

    #[test]
    fn cover_rect_degenerate() {
        let (x, y, w, h) = cover_rect(0.0, 0.0, 100.0, 50.0);
        assert_eq!((x, y, w, h), (0.0, 0.0, 100.0, 50.0));
    }

    #[test]
    fn panel_rect_has_margin() {
        let (x, y, w, h) = panel_rect(640.0, 100.0);
        assert_eq!(x, MARGIN);
        assert_eq!(y, MARGIN);
        assert!(w > 640.0);
        assert!(h > 100.0);
    }

    #[test]
    fn file_name_basic() {
        let n = file_name("cargo test", "2026-12-22-0914");
        assert_eq!(n, "vaanam-cargo-test-2026-12-22-0914.png");
    }

    #[test]
    fn file_name_hostile() {
        let n = file_name("../../x", "2026-12-22-0914");
        assert!(n.starts_with("vaanam-x-"));
        assert!(!n.contains('/'));
        let stem = n.strip_suffix(".png").unwrap_or(&n);
        assert!(!stem.contains('.'));
        let n = file_name("", "2026-12-22-0914");
        assert_eq!(n, "vaanam-2026-12-22-0914.png");
        let n = file_name("!!!", "2026-12-22-0914");
        assert_eq!(n, "vaanam-2026-12-22-0914.png");
    }

    #[test]
    fn file_name_unicode() {
        let n = file_name("echo \u{4f60}\u{597d}", "2026-12-22-0914");
        assert!(n.starts_with("vaanam-echo-"));
        assert!(n.is_ascii());
    }

    #[test]
    fn file_name_length() {
        let n = file_name(&"a".repeat(200), "2026-12-22-0914");
        assert!(n.len() <= 60);
        assert!(n.ends_with(".png"));
    }

    #[test]
    fn risky_detects_secret() {
        let card = Card {
            command: "export TOKEN=abc".to_string(),
            lines: vec![],
            footer: String::new(),
            failed: false,
            fg: [1.0; 3],
            accent: [1.0; 3],
            font: "monospace".to_string(),
            palette_bg: [0.0; 3],
        };
        assert!(risky(&card));
    }

    #[test]
    fn risky_clean() {
        let card = Card {
            command: "ls -la".to_string(),
            lines: vec![vec![run("file.txt")]],
            footer: String::new(),
            failed: false,
            fg: [1.0; 3],
            accent: [1.0; 3],
            font: "monospace".to_string(),
            palette_bg: [0.0; 3],
        };
        assert!(!risky(&card));
    }

    #[test]
    fn risky_output_secret() {
        let card = Card {
            command: "cat .env".to_string(),
            lines: vec![vec![run("API_KEY=abc")]],
            footer: String::new(),
            failed: false,
            fg: [1.0; 3],
            accent: [1.0; 3],
            font: "monospace".to_string(),
            palette_bg: [0.0; 3],
        };
        assert!(risky(&card));
    }

    /// Any text may be on the screen: nothing of it may stop the program.
    #[test]
    fn random_text_never_panics() {
        let bits = [
            "a", "7", "12", " ", "  ", "/", "~", ".", ":", "@", "-", "\"", "'", "(", ")", "[", "]", "http://", "https://", "a.rs", "e4f1a2b", "\u{e9}",
            "\u{0ba4}\u{0bae}\u{0bbf}", "\u{1f600}", "\u{20ac}", "e\u{301}", "192.0.2.7", "8080", "2026-12-22", "&", "&#", ";", "<", ">", "<b>", "</b>",
            "<font color=\"#ff0000\">", "</font>", "&amp;", "&#8364;", "\n",
        ];
        let mut x: u64 = 88172645463325252;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        for _ in 0..20_000 {
            let len = next(40);
            let s: String = (0..len).map(|_| bits[next(bits.len())]).collect();
            let _ = super::trim(super::parse_html(&s), 5);
            let _ = super::file_name(&s, "2026-12-22-1000");
        }
    }
}
