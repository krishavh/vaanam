//! Pure decoding of inline pictures sent by programs: sixel, iTerm2 OSC 1337 File=,
//! and kitty graphics commands. The input is untrusted: every size is checked,
//! every sum is checked or saturating, and no input number reserves memory before
//! it has been validated. No file path from a program is used; only the data in
//! the sequence. This module has no GTK and no unsafe code.

use crate::prognote::base64;

pub const MAX_SIDE: u32 = 8192;
pub const MAX_PIXELS: usize = 8_000_000;
/// Bytes of an encoded picture (PNG, JPEG), after base64.
pub const MAX_FILE: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    /// 4 bytes for each pixel: red, green, blue, alpha (not premultiplied); length = w * h * 4.
    Rgba(Vec<u8>),
    /// A whole PNG or JPEG file; its header was read and gave the size.
    File(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub data: Data,
}

/// Where the cursor goes after the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Stay,
    LastRowStart,
    LastRowEnd,
}

/// Wanted size. 0 = not given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Want {
    pub cols: u32,
    pub rows: u32,
    pub px_w: u32,
    pub px_h: u32,
    pub percent_w: u32,
}

/// What text that is written later does with the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Over {
    /// Sixel, iTerm2: every written cell replaces the picture there.
    #[default]
    Replace,
    /// Kitty without z: a visible character shows, blanks do not.
    Text,
    /// Kitty with z: the program decides by itself.
    Free,
}

/// Which part is shown and how it lies. `part` = x, y, w, h in pixels of the picture, w or h 0 = up to the edge. `dx`, `dy` = pixels inside the first cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Look {
    pub part: (u32, u32, u32, u32),
    pub dx: u32,
    pub dy: u32,
    pub z: i32,
    pub placement: u32,
    pub over: Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Show at the cursor. id 0 = no id. `keep`: also remember it under its id.
    Show {
        id: u32,
        picture: Picture,
        want: Want,
        after: After,
        keep: bool,
        look: Look,
    },
    /// Remember only.
    Keep { id: u32, picture: Picture },
    /// Show a remembered one at the cursor.
    ShowKept { id: u32, want: Want, after: After, look: Look },
    /// A picture that placeholder characters show; nothing is shown at the cursor.
    Virtual {
        id: u32,
        placement: u32,
        cols: u32,
        rows: u32,
        picture: Option<Picture>,
    },
    /// Remove from the screen; `forget` also from memory.
    Delete { what: crate::picplan::What, forget: bool },
    /// The program cleared the whole screen from the upper left corner.
    EraseBelow,
}

fn valid_dims(w: u32, h: u32) -> bool {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return false;
    }
    match (w as usize).checked_mul(h as usize) {
        Some(p) => p <= MAX_PIXELS,
        None => false,
    }
}

fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let s = data.get(at..end)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let s = data.get(at..end)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

/// Width and height from the header of a PNG or JPEG file; None = another kind, broken, or over a limit.
pub fn file_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() >= 8 && data.get(0..8) == Some(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        if data.len() < 24 {
            return None;
        }
        if be_u32(data, 8)? != 13 {
            return None;
        }
        if data.get(12..16) != Some(b"IHDR") {
            return None;
        }
        let w = be_u32(data, 16)?;
        let h = be_u32(data, 20)?;
        if !valid_dims(w, h) {
            return None;
        }
        return Some((w, h));
    }

    if data.len() >= 2 && data.get(0..2) == Some(&[0xFF, 0xD8]) {
        let mut i = 2usize;
        let mut markers = 0usize;
        while i < data.len() && markers < 4096 {
            if data.get(i) != Some(&0xFF) {
                i = i.saturating_add(1);
                continue;
            }
            while i < data.len() && data.get(i) == Some(&0xFF) {
                i = i.saturating_add(1);
            }
            if i >= data.len() {
                return None;
            }
            let marker = *data.get(i)?;
            i = i.saturating_add(1);
            markers = markers.saturating_add(1);

            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                continue;
            }
            if marker == 0xD9 || marker == 0xDA {
                return None;
            }
            let seg_len = be_u16(data, i)? as usize;
            if seg_len < 2 {
                return None;
            }
            if (0xC0..=0xCF).contains(&marker)
                && marker != 0xC4
                && marker != 0xC8
                && marker != 0xCC
            {
                if seg_len < 7 {
                    return None;
                }
                let h = be_u16(data, i.checked_add(3)?)? as u32;
                let w = be_u16(data, i.checked_add(5)?)? as u32;
                if !valid_dims(w, h) {
                    return None;
                }
                return Some((w, h));
            }
            let next = i.checked_add(seg_len)?;
            if next > data.len() {
                return None;
            }
            i = next;
        }
    }
    None
}

const MAX_WRITES: usize = 64 * MAX_PIXELS / 8;

const VT340: [[u8; 3]; 16] = [
    [0, 0, 0],
    [51, 51, 204],
    [204, 33, 33],
    [51, 204, 51],
    [204, 51, 204],
    [51, 204, 204],
    [204, 204, 51],
    [135, 135, 135],
    [66, 66, 66],
    [84, 84, 153],
    [153, 66, 66],
    [84, 153, 84],
    [153, 84, 153],
    [84, 153, 153],
    [153, 153, 84],
    [204, 204, 204],
];

fn pct(v: u32) -> u8 {
    let c = v.min(100);
    ((c * 255) / 100) as u8
}

fn hls_to_rgb(h: u32, l: u32, s: u32) -> [u8; 3] {
    let h = h % 360;
    let l = (l.min(100) as f64) / 100.0;
    let s = (s.min(100) as f64) / 100.0;
    if s <= 0.0 {
        let v = (l.clamp(0.0, 1.0) * 255.0).round() as u8;
        return [v, v, v];
    }
    let std_h = ((h + 240) % 360) as f64;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = std_h / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let r = ((r1 + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = ((g1 + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = ((b1 + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    [r, g, b]
}

struct Canvas {
    stride: usize,
    rows: usize,
    buf: Vec<u8>,
}

impl Canvas {
    fn new() -> Canvas {
        Canvas {
            stride: 0,
            rows: 0,
            buf: Vec::new(),
        }
    }

    fn grow_stride(&mut self, need: usize) -> Option<()> {
        let mut ns = if self.stride == 0 {
            64
        } else {
            self.stride.saturating_mul(2)
        };
        while ns < need {
            ns = ns.saturating_mul(2);
        }
        if ns > MAX_SIDE as usize {
            ns = MAX_SIDE as usize;
        }
        if ns < need {
            return None;
        }
        if ns == self.stride {
            return Some(());
        }
        let total = ns.checked_mul(self.rows)?.checked_mul(4)?;
        if total > MAX_PIXELS.saturating_mul(2).saturating_mul(4) {
            return None;
        }
        let mut nb = vec![0u8; total];
        if self.rows > 0 && self.stride > 0 {
            let old_row = self.stride.checked_mul(4)?;
            let new_row = ns.checked_mul(4)?;
            for r in 0..self.rows {
                let src_start = r.checked_mul(old_row)?;
                let src_end = src_start.checked_add(old_row)?;
                let dst_start = r.checked_mul(new_row)?;
                let dst_end = dst_start.checked_add(old_row)?;
                let src = self.buf.get(src_start..src_end)?;
                let dst = nb.get_mut(dst_start..dst_end)?;
                dst.copy_from_slice(src);
            }
        }
        self.buf = nb;
        self.stride = ns;
        Some(())
    }

    fn grow_rows(&mut self, need: usize) -> Option<()> {
        let mut nr = if self.rows == 0 {
            64
        } else {
            self.rows.saturating_mul(2)
        };
        while nr < need {
            nr = nr.saturating_mul(2);
        }
        if nr > MAX_SIDE as usize {
            nr = MAX_SIDE as usize;
        }
        if nr < need {
            return None;
        }
        if nr == self.rows {
            return Some(());
        }
        let total = self.stride.checked_mul(nr)?.checked_mul(4)?;
        if total > MAX_PIXELS.saturating_mul(2).saturating_mul(4) {
            return None;
        }
        self.buf.resize(total, 0);
        self.rows = nr;
        Some(())
    }

    fn ensure(&mut self, x: usize, y: usize) -> Option<()> {
        if x >= MAX_SIDE as usize || y >= MAX_SIDE as usize {
            return None;
        }
        if x >= self.stride {
            self.grow_stride(x.checked_add(1)?)?;
        }
        if y >= self.rows {
            self.grow_rows(y.checked_add(1)?)?;
        }
        Some(())
    }

    fn fill_run(&mut self, x: usize, y: usize, count: usize, rgb: [u8; 3]) -> Option<()> {
        if count == 0 {
            return Some(());
        }
        let end_x = x.checked_add(count)?;
        if end_x > MAX_SIDE as usize || y >= MAX_SIDE as usize {
            return None;
        }
        self.ensure(end_x.checked_sub(1)?, y)?;
        let row_start = y.checked_mul(self.stride)?.checked_mul(4)?;
        let start = row_start.checked_add(x.checked_mul(4)?)?;
        let end = start.checked_add(count.checked_mul(4)?)?;
        let slice = self.buf.get_mut(start..end)?;
        for px in slice.chunks_exact_mut(4) {
            px[0] = rgb[0];
            px[1] = rgb[1];
            px[2] = rgb[2];
            px[3] = 255;
        }
        Some(())
    }

    fn finish(self, w: u32, h: u32) -> Option<Vec<u8>> {
        if !valid_dims(w, h) {
            return None;
        }
        let w = w as usize;
        let h = h as usize;
        let total = w.checked_mul(h)?.checked_mul(4)?;
        let mut out = vec![0u8; total];
        let copy_w = w.min(self.stride);
        let copy_rows = h.min(self.rows);
        if copy_w > 0 && copy_rows > 0 {
            let src_row = self.stride.checked_mul(4)?;
            let dst_row = w.checked_mul(4)?;
            let copy_bytes = copy_w.checked_mul(4)?;
            for y in 0..copy_rows {
                let src_start = y.checked_mul(src_row)?;
                let src_end = src_start.checked_add(copy_bytes)?;
                let dst_start = y.checked_mul(dst_row)?;
                let dst_end = dst_start.checked_add(copy_bytes)?;
                let src = self.buf.get(src_start..src_end)?;
                let dst = out.get_mut(dst_start..dst_end)?;
                dst.copy_from_slice(src);
            }
        }
        Some(out)
    }
}

fn parse_u32(data: &[u8], i: &mut usize) -> Option<u32> {
    let start = *i;
    let mut v: u32 = 0;
    let mut any = false;
    while let Some(&b) = data.get(*i) {
        if !b.is_ascii_digit() {
            break;
        }
        any = true;
        v = v.saturating_mul(10).saturating_add((b - b'0') as u32);
        *i = i.saturating_add(1);
    }
    if any {
        Some(v)
    } else {
        *i = start;
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_run(
    canvas: &mut Canvas,
    colors: &[[u8; 3]; 1024],
    cur: usize,
    x: usize,
    band: usize,
    count: usize,
    bits: u8,
    max_x: &mut usize,
    max_drawn_y: &mut usize,
    drawn: &mut bool,
    writes: &mut usize,
) -> Option<()> {
    let end_x = x.checked_add(count)?;
    if end_x > MAX_SIDE as usize {
        return None;
    }
    let y0 = band.checked_mul(6)?;
    if y0 >= MAX_SIDE as usize {
        return None;
    }
    let y_end = y0.checked_add(5)?;
    if y_end >= MAX_SIDE as usize {
        return None;
    }
    *max_x = (*max_x).max(end_x);
    let rgb = *colors.get(cur)?;
    for bit in 0..6u32 {
        if (bits & (1 << bit)) != 0 {
            let y = y0.checked_add(bit as usize)?;
            *writes = writes.saturating_add(count);
            if *writes > MAX_WRITES {
                return None;
            }
            canvas.fill_run(x, y, count, rgb)?;
            *drawn = true;
            *max_drawn_y = (*max_drawn_y).max(y.checked_add(1)?);
        }
    }
    Some(())
}

/// Decode a sixel sequence. `text` is the bytes between `ESC P` and the end.
pub fn sixel(text: &[u8]) -> Option<Picture> {
    let qpos = text.iter().position(|&b| b == b'q')?;
    let data = text.get(qpos.checked_add(1)?..)?;

    let mut colors = [[0u8; 3]; 1024];
    for (i, c) in VT340.iter().enumerate() {
        if let Some(slot) = colors.get_mut(i) {
            *slot = *c;
        }
    }
    let mut cur = 0usize;
    let mut canvas = Canvas::new();
    let mut x: usize = 0;
    let mut band: usize = 0;
    let mut max_x: usize = 0;
    let mut max_drawn_y: usize = 0;
    let mut raster_w: u32 = 0;
    let mut raster_h: u32 = 0;
    let mut drawn = false;
    let mut writes: usize = 0;

    let mut i = 0usize;
    while i < data.len() {
        let b = *data.get(i)?;
        match b {
            b'"' => {
                i = i.saturating_add(1);
                let mut nums = [0u32; 4];
                let mut got = 0usize;
                for slot in nums.iter_mut() {
                    if let Some(v) = parse_u32(data, &mut i) {
                        *slot = v;
                        got = got.saturating_add(1);
                        if data.get(i) == Some(&b';') {
                            i = i.saturating_add(1);
                        } else {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if got >= 4 {
                    let ph = nums[2];
                    let pv = nums[3];
                    if valid_dims(ph, pv) {
                        raster_w = ph;
                        raster_h = pv;
                    }
                }
            }
            b'#' => {
                i = i.saturating_add(1);
                let n = match parse_u32(data, &mut i) {
                    Some(v) => v,
                    None => continue,
                };
                let idx = (n % 1024) as usize;
                if data.get(i) == Some(&b';') {
                    i = i.saturating_add(1);
                    let mode = parse_u32(data, &mut i);
                    if data.get(i) == Some(&b';') {
                        i = i.saturating_add(1);
                    }
                    match mode {
                        Some(2) => {
                            let r = parse_u32(data, &mut i);
                            if data.get(i) == Some(&b';') {
                                i = i.saturating_add(1);
                            }
                            let g = parse_u32(data, &mut i);
                            if data.get(i) == Some(&b';') {
                                i = i.saturating_add(1);
                            }
                            let bl = parse_u32(data, &mut i);
                            if let (Some(r), Some(g), Some(bl)) = (r, g, bl) {
                                if let Some(slot) = colors.get_mut(idx) {
                                    *slot = [pct(r), pct(g), pct(bl)];
                                }
                            }
                        }
                        Some(1) => {
                            let h = parse_u32(data, &mut i);
                            if data.get(i) == Some(&b';') {
                                i = i.saturating_add(1);
                            }
                            let l = parse_u32(data, &mut i);
                            if data.get(i) == Some(&b';') {
                                i = i.saturating_add(1);
                            }
                            let s = parse_u32(data, &mut i);
                            if let (Some(h), Some(l), Some(s)) = (h, l, s) {
                                if let Some(slot) = colors.get_mut(idx) {
                                    *slot = hls_to_rgb(h, l, s);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                cur = idx;
            }
            b'!' => {
                i = i.saturating_add(1);
                let n = parse_u32(data, &mut i).unwrap_or(1);
                let ch = *data.get(i)?;
                i = i.saturating_add(1);
                let mut count = if n == 0 { 1 } else { n as usize };
                if x >= MAX_SIDE as usize {
                    return None;
                }
                let left = (MAX_SIDE as usize).saturating_sub(x);
                if count > left {
                    count = left;
                }
                if count == 0 {
                    continue;
                }
                if (b'?'..=b'~').contains(&ch) {
                    let bits = ch.saturating_sub(63);
                    draw_run(
                        &mut canvas,
                        &colors,
                        cur,
                        x,
                        band,
                        count,
                        bits,
                        &mut max_x,
                        &mut max_drawn_y,
                        &mut drawn,
                        &mut writes,
                    )?;
                    x = x.checked_add(count)?;
                } else if ch == b'$' {
                    x = 0;
                } else if ch == b'-' {
                    for _ in 0..count {
                        band = band.saturating_add(1);
                        if band.checked_mul(6).map_or(true, |v| v >= MAX_SIDE as usize) {
                            return None;
                        }
                    }
                    x = 0;
                }
            }
            b'$' => {
                x = 0;
                i = i.saturating_add(1);
            }
            b'-' => {
                band = band.saturating_add(1);
                if band.checked_mul(6).map_or(true, |v| v >= MAX_SIDE as usize) {
                    return None;
                }
                x = 0;
                i = i.saturating_add(1);
            }
            b'?'..=b'~' => {
                let bits = b.saturating_sub(63);
                draw_run(
                    &mut canvas,
                    &colors,
                    cur,
                    x,
                    band,
                    1,
                    bits,
                    &mut max_x,
                    &mut max_drawn_y,
                    &mut drawn,
                    &mut writes,
                )?;
                x = x.saturating_add(1);
                i = i.saturating_add(1);
            }
            _ => {
                i = i.saturating_add(1);
            }
        }
    }

    if !drawn {
        return None;
    }
    let mut w = max_x as u32;
    let mut h = max_drawn_y as u32;
    if raster_w > 0 && raster_h > 0 {
        w = w.max(raster_w);
        h = h.max(raster_h);
    }
    if !valid_dims(w, h) {
        return None;
    }
    let rgba = canvas.finish(w, h)?;
    Some(Picture {
        w,
        h,
        data: Data::Rgba(rgba),
    })
}

enum Size {
    Auto,
    Cells(u32),
    Px(u32),
    Percent(u32),
}

fn parse_size(v: &str) -> Size {
    if v == "auto" {
        return Size::Auto;
    }
    if let Some(n) = v.strip_suffix("px") {
        return match n.parse::<u32>() {
            Ok(x) => Size::Px(x),
            Err(_) => Size::Auto,
        };
    }
    if let Some(n) = v.strip_suffix('%') {
        return match n.parse::<u32>() {
            Ok(x) => Size::Percent(x),
            Err(_) => Size::Auto,
        };
    }
    match v.parse::<u32>() {
        Ok(x) => Size::Cells(x),
        Err(_) => Size::Auto,
    }
}

/// Decode an iTerm2 OSC 1337 File= payload.
pub fn iterm(payload: &[u8]) -> Option<Order> {
    let s = std::str::from_utf8(payload).ok()?;
    let rest = s.strip_prefix("File=")?;
    let colon = rest.find(':')?;
    let head = rest.get(..colon)?;
    let b64 = rest.get(colon.checked_add(1)?..)?;
    let mut inline = false;
    let mut want = Want::default();
    for part in head.split(';') {
        let mut kv = part.splitn(2, '=');
        let k = kv.next()?;
        let v = kv.next().unwrap_or("");
        match k {
            "inline" => inline = v == "1",
            "width" => match parse_size(v) {
                Size::Cells(x) => want.cols = x,
                Size::Px(x) => want.px_w = x,
                Size::Percent(x) => want.percent_w = x,
                Size::Auto => {}
            },
            "height" => match parse_size(v) {
                Size::Cells(x) => want.rows = x,
                Size::Px(x) => want.px_h = x,
                Size::Percent(_) | Size::Auto => {}
            },
            _ => {}
        }
    }
    if !inline {
        return None;
    }
    let bytes = base64(b64.as_bytes())?;
    if bytes.len() > MAX_FILE {
        return None;
    }
    let (w, h) = file_size(&bytes)?;
    Some(Order::Show {
        id: 0,
        picture: Picture {
            w,
            h,
            data: Data::File(bytes),
        },
        want,
        after: After::LastRowEnd,
        keep: false,
        look: Look::default(),
    })
}

#[derive(Clone, Debug)]
struct Command {
    action: u8,
    format: u32,
    inline: bool,
    s: u32,
    v: u32,
    c: u32,
    r: u32,
    id: u32,
    number: u32,
    placement: u32,
    quiet: u32,
    stay: bool,
    more: bool,
    delete: u8,
    pack: Option<u8>,
    placeholder: bool,
    has_action: bool,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    dx: u32,
    dy: u32,
    z: Option<i32>,
}

fn parse(head: &[u8]) -> Command {
    let mut c = Command {
        action: b't',
        format: 32,
        inline: true,
        s: 0,
        v: 0,
        c: 0,
        r: 0,
        id: 0,
        number: 0,
        placement: 0,
        quiet: 0,
        stay: false,
        more: false,
        delete: 0,
        pack: None,
        placeholder: false,
        has_action: false,
        x: 0,
        y: 0,
        w: 0,
        h: 0,
        dx: 0,
        dy: 0,
        z: None,
    };
    for part in head.split(|&b| b == b',') {
        if part.is_empty() {
            continue;
        }
        let mut it = part.splitn(2, |&b| b == b'=');
        let key = it.next().unwrap_or(&[]);
        let val = it.next().unwrap_or(&[]);
        let val_str = std::str::from_utf8(val).unwrap_or("");
        match key {
            b"a" => {
                c.has_action = true;
                if let Some(&ch) = val.first() {
                    c.action = ch;
                }
            }
            b"f" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.format = n;
                }
            }
            b"t" => c.inline = val == b"d",
            b"s" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.s = n;
                }
            }
            b"v" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.v = n;
                }
            }
            b"m" => c.more = val == b"1",
            b"i" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.id = n;
                }
            }
            b"I" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.number = n;
                }
            }
            b"p" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.placement = n;
                }
            }
            b"c" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.c = n;
                }
            }
            b"r" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.r = n;
                }
            }
            b"C" => c.stay = val == b"1",
            b"q" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.quiet = n;
                }
            }
            b"d" => c.delete = val.first().copied().unwrap_or(0),
            b"o" => c.pack = val.first().copied(),
            b"U" => c.placeholder = val == b"1",
            b"x" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.x = n;
                }
            }
            b"y" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.y = n;
                }
            }
            b"w" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.w = n;
                }
            }
            b"h" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.h = n;
                }
            }
            b"X" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.dx = n;
                }
            }
            b"Y" => {
                if let Ok(n) = val_str.parse::<u32>() {
                    c.dy = n;
                }
            }
            b"z" => {
                if let Ok(n) = val_str.parse::<i32>() {
                    c.z = Some(n);
                }
            }
            _ => {}
        }
    }
    c
}

fn answer(c: &Command, error: Option<&str>) -> Option<Vec<u8>> {
    if c.id == 0 && c.number == 0 {
        return None;
    }
    if error.is_none() && c.quiet >= 1 {
        return None;
    }
    if error.is_some() && c.quiet == 2 {
        return None;
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"\x1b_G");
    if c.id != 0 {
        out.extend_from_slice(format!("i={}", c.id).as_bytes());
        if c.number != 0 || c.placement != 0 {
            out.push(b',');
        }
    }
    if c.number != 0 {
        out.extend_from_slice(format!("I={}", c.number).as_bytes());
        if c.placement != 0 {
            out.push(b',');
        }
    }
    if c.placement != 0 {
        out.extend_from_slice(format!("p={}", c.placement).as_bytes());
    }
    match error {
        None => out.extend_from_slice(b";OK\x1b\\"),
        Some(msg) => {
            out.push(b';');
            out.extend_from_slice(msg.as_bytes());
            out.extend_from_slice(b"\x1b\\");
        }
    }
    Some(out)
}

fn decode_picture(format: u32, s: u32, v: u32, data: Vec<u8>) -> Result<Picture, &'static str> {
    if format == 100 {
        if data.len() > MAX_FILE {
            return Err("EFBIG:too big");
        }
        let (w, h) = file_size(&data).ok_or("EBADPNG:not a PNG")?;
        if !(data.len() >= 8 && data.get(0..8) == Some(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])) {
            return Err("EBADPNG:not a PNG");
        }
        return Ok(Picture {
            w,
            h,
            data: Data::File(data),
        });
    }
    if format == 24 || format == 32 {
        if s == 0 || v == 0 || s > MAX_SIDE || v > MAX_SIDE {
            return Err("EINVAL:size");
        }
        let pixels = (s as usize).checked_mul(v as usize).ok_or("EINVAL:size")?;
        if pixels > MAX_PIXELS {
            return Err("EINVAL:size");
        }
        let bpp = if format == 24 { 3usize } else { 4usize };
        let need = pixels.checked_mul(bpp).ok_or("EINVAL:size")?;
        if data.len() < need {
            return Err("ENODATA:not enough data");
        }
        let mut rgba = Vec::with_capacity(pixels.checked_mul(4).ok_or("EINVAL:size")?);
        if format == 24 {
            for chunk in data.get(..need).unwrap_or(&[]).chunks_exact(3) {
                rgba.push(chunk[0]);
                rgba.push(chunk[1]);
                rgba.push(chunk[2]);
                rgba.push(255);
            }
        } else {
            rgba.extend_from_slice(data.get(..need).unwrap_or(&[]));
        }
        return Ok(Picture {
            w: s,
            h: v,
            data: Data::Rgba(rgba),
        });
    }
    Err("EINVAL:not supported")
}

/// Decoder for kitty graphics commands.
pub struct Kitty {
    open: Option<(Command, Vec<u8>, bool)>,
    known: std::sync::Arc<std::sync::Mutex<Vec<u32>>>,
    numbers: Vec<(u32, u32)>,
    next_id: u32,
}

impl Kitty {
    #[cfg(test)]
    pub fn new() -> Kitty {
        Kitty::with_known(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())))
    }

    pub fn with_known(known: std::sync::Arc<std::sync::Mutex<Vec<u32>>>) -> Kitty {
        Kitty {
            open: None,
            known,
            numbers: Vec::new(),
            next_id: 0x7000_0000,
        }
    }

    fn remember_id(&mut self, id: u32) {
        if id == 0 {
            return;
        }
        let mut g = self.known.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(pos) = g.iter().position(|&k| k == id) {
            g.remove(pos);
        }
        g.push(id);
        if g.len() > 256 {
            g.remove(0);
        }
    }

    fn forget_id(&mut self, id: u32) {
        let mut g = self.known.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(pos) = g.iter().position(|&k| k == id) {
            g.remove(pos);
        }
    }

    fn contains_id(&self, id: u32) -> bool {
        let g = self.known.lock().unwrap_or_else(|p| p.into_inner());
        g.contains(&id)
    }

    fn alloc_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            if id == 0 {
                continue;
            }
            if !self.contains_id(id) {
                return id;
            }
        }
    }

    fn remember_number(&mut self, number: u32, id: u32) {
        self.numbers.push((number, id));
        if self.numbers.len() > 256 {
            self.numbers.remove(0);
        }
    }

    fn find_number(&self, number: u32) -> Option<u32> {
        self.numbers
            .iter()
            .rev()
            .find(|&&(n, _)| n == number)
            .map(|&(_, id)| id)
    }

    /// One graphics command (the bytes between `ESC _ G` and the end). Gives an order for the window and an answer for the program.
    pub fn take(&mut self, payload: &[u8]) -> (Option<Order>, Option<Vec<u8>>) {
        let semi = payload.iter().position(|&b| b == b';');
        let (head_bytes, data_bytes) = match semi {
            Some(pos) => (
                payload.get(..pos).unwrap_or(&[]),
                payload.get(pos.saturating_add(1)..).unwrap_or(&[]),
            ),
            None => (payload, &[][..]),
        };
        let mut cmd = parse(head_bytes);
        let is_continuation = self.open.is_some() && !cmd.has_action;

        if !is_continuation && cmd.number != 0 && cmd.id == 0 {
            match cmd.action {
                b't' | b'T' => {
                    let new_id = self.alloc_id();
                    cmd.id = new_id;
                    self.remember_number(cmd.number, new_id);
                }
                b'p' => {
                    if let Some(id) = self.find_number(cmd.number) {
                        cmd.id = id;
                    }
                }
                b'd' => {
                    if cmd.delete == b'n' || cmd.delete == b'N' {
                        if let Some(id) = self.find_number(cmd.number) {
                            cmd.id = id;
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some((mut open_cmd, mut buf, failed)) = self.open.take() {
            if !cmd.has_action {
                open_cmd.more = cmd.more;
                if failed {
                    if open_cmd.more {
                        self.open = Some((open_cmd, buf, true));
                        return (None, None);
                    }
                    return (None, None);
                }
                if !data_bytes.is_empty() {
                    match base64(data_bytes) {
                        Some(decoded) => {
                            let limit = data_limit(&open_cmd);
                            if buf.len().saturating_add(decoded.len()) > limit {
                                let ans = answer(&open_cmd, Some("EFBIG:too big"));
                                if open_cmd.more {
                                    self.open = Some((open_cmd, buf, true));
                                    return (None, ans);
                                }
                                return (None, ans);
                            }
                            buf.extend_from_slice(&decoded);
                        }
                        None => {
                            let ans = answer(&open_cmd, Some("EINVAL:bad base64"));
                            if open_cmd.more {
                                self.open = Some((open_cmd, buf, true));
                                return (None, ans);
                            }
                            return (None, ans);
                        }
                    }
                }
                if open_cmd.more {
                    self.open = Some((open_cmd, buf, false));
                    return (None, None);
                }
                return self.finish(open_cmd, buf);
            }
            // a new command with an action throws the open one away
        }

        if cmd.has_action && cmd.action == b'd' {
            let forget = cmd.delete.is_ascii_uppercase();
            let what = match cmd.delete {
                b'i' | b'I' => {
                    if cmd.id == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Id {
                        id: cmd.id,
                        placement: cmd.placement,
                    }
                }
                b'n' | b'N' => {
                    if cmd.id == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Id {
                        id: cmd.id,
                        placement: cmd.placement,
                    }
                }
                b'c' | b'C' => crate::picplan::What::Cursor,
                b'p' | b'P' => {
                    if cmd.x == 0 || cmd.y == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Cell(cmd.x, cmd.y)
                }
                b'q' | b'Q' => {
                    if cmd.x == 0 || cmd.y == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::CellZ(cmd.x, cmd.y, cmd.z.unwrap_or(0))
                }
                b'r' | b'R' => {
                    if cmd.x == 0 || cmd.y == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Range(cmd.x, cmd.y)
                }
                b'x' | b'X' => {
                    if cmd.x == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Column(cmd.x)
                }
                b'y' | b'Y' => {
                    if cmd.y == 0 {
                        return (None, None);
                    }
                    crate::picplan::What::Row(cmd.y)
                }
                b'z' | b'Z' => crate::picplan::What::Z(cmd.z.unwrap_or(0)),
                b'a' | b'A' => crate::picplan::What::All,
                0 => crate::picplan::What::All,
                _ => return (None, None),
            };
            if forget {
                if let crate::picplan::What::Id { id, placement } = what {
                    if placement == 0 {
                        self.forget_id(id);
                    }
                }
            }
            return (Order::Delete { what, forget }.into(), None);
        }

        if cmd.has_action && cmd.action != b't' && cmd.action != b'T' && cmd.action != b'p' && cmd.action != b'q' {
            let ans = answer(&cmd, Some("EINVAL:not supported"));
            return (None, ans);
        }

        if cmd.has_action && cmd.action == b'p' {
            let known = self.contains_id(cmd.id);
            let ans = if known {
                answer(&cmd, None)
            } else {
                answer(&cmd, Some("ENOENT:no such picture"))
            };
            if !known {
                return (None, ans);
            }
            if cmd.placeholder {
                if cmd.id == 0 {
                    return (None, None);
                }
                return (
                    Some(Order::Virtual {
                        id: cmd.id,
                        placement: cmd.placement,
                        cols: cmd.c,
                        rows: cmd.r,
                        picture: None,
                    }),
                    ans,
                );
            }
            let after = if cmd.stay { After::Stay } else { After::LastRowEnd };
            let want = Want {
                cols: cmd.c,
                rows: cmd.r,
                ..Want::default()
            };
            let look = Look {
                part: (cmd.x, cmd.y, cmd.w, cmd.h),
                dx: cmd.dx,
                dy: cmd.dy,
                z: cmd.z.unwrap_or(0),
                placement: cmd.placement,
                over: if cmd.z.is_some() {
                    Over::Free
                } else {
                    Over::Text
                },
            };
            return (
                Some(Order::ShowKept {
                    id: cmd.id,
                    want,
                    after,
                    look,
                }),
                ans,
            );
        }

        // t, T, q: check first
        if !cmd.inline {
            let ans = answer(&cmd, Some("EINVAL:only inline data"));
            return self.after_error(cmd, ans);
        }
        if let Some(p) = cmd.pack {
            if p != b'z' {
                let ans = answer(&cmd, Some("EINVAL:not supported"));
                return self.after_error(cmd, ans);
            }
            if cmd.format != 24 && cmd.format != 32 && cmd.format != 100 {
                let ans = answer(&cmd, Some("EINVAL:not supported"));
                return self.after_error(cmd, ans);
            }
        }
        if cmd.format != 24 && cmd.format != 32 && cmd.format != 100 {
            let ans = answer(&cmd, Some("EINVAL:not supported"));
            return self.after_error(cmd, ans);
        }
        if (cmd.format == 24 || cmd.format == 32)
            && (cmd.s == 0 || cmd.v == 0 || cmd.s > MAX_SIDE || cmd.v > MAX_SIDE)
        {
            let ans = answer(&cmd, Some("EINVAL:size"));
            return self.after_error(cmd, ans);
        }

        let mut buf = Vec::new();
        if !data_bytes.is_empty() {
            match base64(data_bytes) {
                Some(decoded) => {
                    let limit = data_limit(&cmd);
                    if decoded.len() > limit {
                        let ans = answer(&cmd, Some("EFBIG:too big"));
                        return self.after_error(cmd, ans);
                    }
                    buf.extend_from_slice(&decoded);
                }
                None => {
                    let ans = answer(&cmd, Some("EINVAL:bad base64"));
                    return self.after_error(cmd, ans);
                }
            }
        }
        if cmd.more {
            self.open = Some((cmd, buf, false));
            return (None, None);
        }
        self.finish(cmd, buf)
    }

    fn after_error(&mut self, cmd: Command, ans: Option<Vec<u8>>) -> (Option<Order>, Option<Vec<u8>>) {
        if cmd.more {
            self.open = Some((cmd, Vec::new(), true));
        }
        (None, ans)
    }

    fn finish(&mut self, cmd: Command, data: Vec<u8>) -> (Option<Order>, Option<Vec<u8>>) {
        let after = if cmd.stay { After::Stay } else { After::LastRowEnd };
        let want = Want {
            cols: cmd.c,
            rows: cmd.r,
            ..Want::default()
        };
        let data = if cmd.pack == Some(b'z') {
            let limit = data_limit(&cmd);
            match crate::picinflate::unpack(&data, limit) {
                Ok(d) => d,
                Err(msg) => {
                    let ans = answer(&cmd, Some(msg));
                    return (None, ans);
                }
            }
        } else {
            data
        };
        let pic = match decode_picture(cmd.format, cmd.s, cmd.v, data) {
            Ok(p) => p,
            Err(msg) => {
                let ans = answer(&cmd, Some(msg));
                return (None, ans);
            }
        };
        if cmd.action == b'q' {
            let ans = answer(&cmd, None);
            return (None, ans);
        }
        if cmd.action == b'T' {
            let keep_it = cmd.id != 0;
            if keep_it {
                self.remember_id(cmd.id);
            }
            let ans = answer(&cmd, None);
            if cmd.placeholder {
                if cmd.id == 0 {
                    return (None, None);
                }
                return (
                    Some(Order::Virtual {
                        id: cmd.id,
                        placement: cmd.placement,
                        cols: cmd.c,
                        rows: cmd.r,
                        picture: Some(pic),
                    }),
                    ans,
                );
            }
            let look = Look {
                part: (cmd.x, cmd.y, cmd.w, cmd.h),
                dx: cmd.dx,
                dy: cmd.dy,
                z: cmd.z.unwrap_or(0),
                placement: cmd.placement,
                over: if cmd.z.is_some() {
                    Over::Free
                } else {
                    Over::Text
                },
            };
            return (
                Some(Order::Show {
                    id: cmd.id,
                    picture: pic,
                    want,
                    after,
                    keep: keep_it,
                    look,
                }),
                ans,
            );
        }
        // a=t
        if cmd.id != 0 {
            self.remember_id(cmd.id);
        }
        let ans = answer(&cmd, None);
        if cmd.id == 0 {
            return (None, ans);
        }
        (Some(Order::Keep { id: cmd.id, picture: pic }), ans)
    }
}

fn data_limit(cmd: &Command) -> usize {
    if cmd.format == 100 {
        MAX_FILE
    } else {
        let bpp = if cmd.format == 24 { 3usize } else { 4usize };
        let pixels = (cmd.s as usize).saturating_mul(cmd.v as usize);
        pixels.saturating_mul(bpp).saturating_add(4096)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sixel_pic(text: &[u8]) -> Option<Picture> {
        sixel(text)
    }

    fn encode(data: &[u8]) -> Vec<u8> {
        const ALPHA: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        for chunk in data.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHA[((n >> 18) & 63) as usize]);
            out.push(ALPHA[((n >> 12) & 63) as usize]);
            if chunk.len() > 1 {
                out.push(ALPHA[((n >> 6) & 63) as usize]);
            } else {
                out.push(b'=');
            }
            if chunk.len() > 2 {
                out.push(ALPHA[(n & 63) as usize]);
            } else {
                out.push(b'=');
            }
        }
        out
    }

    #[test]
    fn sixel_one_dot() {
        let p = sixel_pic(b"q@").expect("dot");
        assert_eq!((p.w, p.h), (1, 1));
        match p.data {
            Data::Rgba(v) => {
                assert_eq!(v.len(), 1 * 1 * 4);
                assert_eq!(&v[0..4], &[0, 0, 0, 255]);
            }
            _ => panic!("rgba"),
        }
    }

    #[test]
    fn sixel_two_bands() {
        let p = sixel_pic(b"q~-~").expect("bands");
        assert_eq!((p.w, p.h), (1, 12));
        match p.data {
            Data::Rgba(v) => {
                assert_eq!(v.len(), 1 * 12 * 4);
                assert_eq!(&v[0..4], &[0, 0, 0, 255]);
                assert_eq!(&v[24..28], &[0, 0, 0, 255]);
            }
            _ => panic!("rgba"),
        }
    }

    #[test]
    fn sixel_repeat() {
        let p = sixel_pic(b"q!3~").expect("repeat");
        assert_eq!((p.w, p.h), (3, 6));
        match p.data {
            Data::Rgba(v) => {
                assert_eq!(v.len(), 3 * 6 * 4);
                for x in 0..3 {
                    assert_eq!(&v[x * 4..x * 4 + 4], &[0, 0, 0, 255]);
                }
            }
            _ => panic!("rgba"),
        }
    }

    #[test]
    fn sixel_colors() {
        let p = sixel_pic(b"q#1;2;100;0;0~").expect("color");
        match p.data {
            Data::Rgba(v) => {
                assert_eq!(&v[0..4], &[255, 0, 0, 255]);
            }
            _ => panic!("rgba"),
        }
    }

    #[test]
    fn sixel_hls_red() {
        let p = sixel_pic(b"q#2;1;120;50;100~").expect("hls");
        match p.data {
            Data::Rgba(v) => {
                assert_eq!(&v[0..4], &[255, 0, 0, 255]);
            }
            _ => panic!("rgba"),
        }
    }

    #[test]
    fn sixel_raster_only() {
        assert!(sixel_pic(b"q\"1;1;10;10").is_none());
    }

    #[test]
    fn sixel_garbage() {
        assert!(sixel_pic(b"q").is_none());
        assert!(sixel_pic(b"q   ").is_none());
        assert!(sixel_pic(b"q\x01\x7f\xff").is_none());
    }

    #[test]
    fn sixel_over_limits() {
        let p = sixel_pic(b"q!8193~").expect("clamped");
        assert_eq!(p.w, MAX_SIDE);
        let p = sixel_pic(b"q\"1;1;8193;1~").expect("raster ignored");
        assert_eq!((p.w, p.h), (1, 6));
        let mut s = Vec::new();
        s.extend_from_slice(b"q");
        for _ in 0..1364 {
            s.push(b'-');
        }
        s.extend_from_slice(b"!8191?~");
        assert!(sixel_pic(&s).is_none());
    }

    #[test]
    fn sixel_one_pixel_height() {
        let p = sixel_pic(b"q@").expect("one pixel");
        assert_eq!((p.w, p.h), (1, 1));
    }

    #[test]
    fn sixel_run_bomb_fast() {
        let mut s = Vec::new();
        s.extend_from_slice(b"q");
        for _ in 0..2000 {
            s.extend_from_slice(b"!8192~$");
        }
        let _ = sixel_pic(&s);
    }

    #[test]
    fn kitty_f24() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=24,s=1,v=1,i=5;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=5;OK\x1b\\"[..]));
        match order {
            Some(Order::Keep { id: 5, picture }) => {
                assert_eq!((picture.w, picture.h), (1, 1));
                match picture.data {
                    Data::Rgba(v) => assert_eq!(v, vec![1, 2, 3, 255]),
                    _ => panic!("rgba"),
                }
            }
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_f32() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,i=5;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        match order {
            Some(Order::Keep { id: 5, picture }) => match picture.data {
                Data::Rgba(v) => assert_eq!(v, vec![1, 2, 3, 4]),
                _ => panic!("rgba"),
            },
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_no_id_no_order() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert!(order.is_none());
        assert!(ans.is_none());
    }

    #[test]
    fn kitty_png_header() {
        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1u32.to_be_bytes());
        png.extend_from_slice(&1u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        let mut k = Kitty::new();
        let data = encode(&png);
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=100,i=5;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        match order {
            Some(Order::Keep { id: 5, picture }) => {
                assert_eq!((picture.w, picture.h), (1, 1));
                assert!(matches!(picture.data, Data::File(_)));
            }
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_parts() {
        let mut k = Kitty::new();
        let p1 = encode(b"\x01\x02");
        let p2 = encode(b"\x03\x04");
        let mut a = Vec::new();
        a.extend_from_slice(b"a=t,f=32,s=1,v=1,m=1,i=5;");
        a.extend_from_slice(&p1);
        let (o1, _) = k.take(&a);
        assert!(o1.is_none());
        let mut b = Vec::new();
        b.extend_from_slice(b"m=1;");
        b.extend_from_slice(&p2);
        let (o2, _) = k.take(&b);
        assert!(o2.is_none());
        let mut c = Vec::new();
        c.extend_from_slice(b"m=0;");
        c.extend_from_slice(&encode(b""));
        let (o3, _) = k.take(&c);
        match o3 {
            Some(Order::Keep { id: 5, picture }) => match picture.data {
                Data::Rgba(v) => assert_eq!(v, vec![1, 2, 3, 4]),
                _ => panic!("rgba"),
            },
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_parts_own_padding() {
        let mut k = Kitty::new();
        let p1 = encode(b"\x01");
        let p2 = encode(b"\x02\x03\x04");
        let mut a = Vec::new();
        a.extend_from_slice(b"a=t,f=32,s=1,v=1,m=1,i=5;");
        a.extend_from_slice(&p1);
        let _ = k.take(&a);
        let mut b = Vec::new();
        b.extend_from_slice(b"m=0;");
        b.extend_from_slice(&p2);
        let (o, _) = k.take(&b);
        match o {
            Some(Order::Keep { id: 5, picture }) => match picture.data {
                Data::Rgba(v) => assert_eq!(v, vec![1, 2, 3, 4]),
                _ => panic!("rgba"),
            },
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_wrong_sizes() {
        let mut k = Kitty::new();
        let data = encode(b"\x01");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=2,v=1,i=1;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert!(order.is_none());
        assert!(ans.is_some());
    }

    #[test]
    fn kitty_query_answer_bytes() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=q,i=7,I=9,p=3,f=24,s=1,v=1;AAAA");
        assert!(order.is_none());
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=7,I=9,p=3;OK\x1b\\"[..]));
    }

    #[test]
    fn kitty_query_file_medium_error() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=q,t=f,i=1");
        assert!(order.is_none());
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=1;EINVAL:only inline data\x1b\\"[..]));
    }

    #[test]
    fn kitty_quiet_first_part_counts() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=t,f=32,s=2,v=1,m=1,i=1,q=2;");
        assert!(order.is_none());
        assert!(ans.is_none());
        let (order, ans) = k.take(b"m=0;");
        assert!(order.is_none());
        assert!(ans.is_none());
    }

    #[test]
    fn kitty_failed_parts_one_answer() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=t,f=32,s=0,v=1,m=1,i=1;");
        assert!(order.is_none());
        assert!(ans.is_some());
        let (order, ans) = k.take(b"m=1;");
        assert!(order.is_none());
        assert!(ans.is_none());
        let (order, ans) = k.take(b"m=1;");
        assert!(order.is_none());
        assert!(ans.is_none());
        let (order, ans) = k.take(b"m=0;");
        assert!(order.is_none());
        assert!(ans.is_none());
    }

    #[test]
    fn kitty_keep_then_show_kept() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,i=5;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        assert!(matches!(order, Some(Order::Keep { id: 5, .. })));
        let (order, ans) = k.take(b"a=p,i=5");
        assert!(ans.is_some());
        assert!(matches!(order, Some(Order::ShowKept { id: 5, .. })));
    }

    #[test]
    fn kitty_quiet() {
        let mut k = Kitty::new();
        let (_, ans) = k.take(b"a=q,i=7,q=1,f=24,s=1,v=1;AAAA");
        assert!(ans.is_none());
        let (_, ans) = k.take(b"a=q,i=7,q=2,f=24,s=1,v=1;AAAA");
        assert!(ans.is_none());
    }

    #[test]
    fn kitty_file_medium_refused() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=t,t=f,i=1");
        assert!(order.is_none());
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=1;EINVAL:only inline data\x1b\\"[..]));
    }

    #[test]
    fn kitty_delete() {
        let mut k = Kitty::new();
        let (order, ans) = k.take(b"a=d,d=i,i=5");
        assert!(ans.is_none());
        assert_eq!(
            order,
            Some(Order::Delete {
                what: crate::picplan::What::Id {
                    id: 5,
                    placement: 0
                },
                forget: false
            })
        );
        let (order, _) = k.take(b"a=d,d=A");
        assert_eq!(
            order,
            Some(Order::Delete {
                what: crate::picplan::What::All,
                forget: true
            })
        );
    }

    #[test]
    fn iterm_inline_zero() {
        assert!(iterm(b"File=inline=0:AAAA").is_none());
    }

    #[test]
    fn iterm_sizes() {
        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&2u32.to_be_bytes());
        png.extend_from_slice(&3u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]);
        let b64 = encode(&png);
        let mut payload = Vec::new();
        payload.extend_from_slice(b"File=inline=1;width=10px;height=20px:");
        payload.extend_from_slice(&b64);
        let order = iterm(&payload);
        match order {
            Some(Order::Show { want, after, .. }) => {
                assert_eq!(want.px_w, 10);
                assert_eq!(want.px_h, 20);
                assert_eq!(after, After::LastRowEnd);
            }
            _ => panic!("show"),
        }
        let mut payload = Vec::new();
        payload.extend_from_slice(b"File=inline=1;width=40;height=5:");
        payload.extend_from_slice(&b64);
        match iterm(&payload) {
            Some(Order::Show { want, .. }) => {
                assert_eq!(want.cols, 40);
                assert_eq!(want.rows, 5);
            }
            _ => panic!("show"),
        }
        let mut payload = Vec::new();
        payload.extend_from_slice(b"File=inline=1;width=40%:");
        payload.extend_from_slice(&b64);
        match iterm(&payload) {
            Some(Order::Show { want, .. }) => {
                assert_eq!(want.percent_w, 40);
            }
            _ => panic!("show"),
        }
    }

    #[test]
    fn kitty_crop_and_look() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=T,f=32,s=1,v=1,i=5,x=1,y=2,w=3,h=4,X=5,Y=6,z=7,p=8;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        match order {
            Some(Order::Show { look, .. }) => {
                assert_eq!(look.part, (1, 2, 3, 4));
                assert_eq!(look.dx, 5);
                assert_eq!(look.dy, 6);
                assert_eq!(look.z, 7);
                assert_eq!(look.placement, 8);
                assert_eq!(look.over, Over::Free);
            }
            _ => panic!("show"),
        }
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=T,f=32,s=1,v=1,i=6;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        match order {
            Some(Order::Show { look, .. }) => {
                assert_eq!(look.over, Over::Text);
                assert_eq!(look.z, 0);
            }
            _ => panic!("show"),
        }
    }

    #[test]
    fn kitty_packed() {
        use gtk4::gio::prelude::*;
        let mut k = Kitty::new();
        let raw = vec![1u8, 2, 3, 4];
        let mut out = vec![0u8; 64];
        let comp = gtk4::gio::ZlibCompressor::new(gtk4::gio::ZlibCompressorFormat::Zlib, 6);
        let (_res, read, written) = comp
            .convert(&raw[..], &mut out[..], gtk4::gio::ConverterFlags::INPUT_AT_END)
            .expect("compress");
        assert_eq!(read, raw.len());
        let packed = out.get(..written).expect("written");
        let data = encode(packed);
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,i=5,o=z;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert!(ans.is_some());
        match order {
            Some(Order::Keep { id: 5, picture }) => match picture.data {
                Data::Rgba(v) => assert_eq!(v, vec![1, 2, 3, 4]),
                _ => panic!("rgba"),
            },
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_packed_too_big() {
        use gtk4::gio::prelude::*;
        let mut k = Kitty::new();
        let raw = vec![0u8; 5000];
        let mut out = vec![0u8; 10000];
        let comp = gtk4::gio::ZlibCompressor::new(gtk4::gio::ZlibCompressorFormat::Zlib, 6);
        let (_res, _read, written) = comp
            .convert(&raw[..], &mut out[..], gtk4::gio::ConverterFlags::INPUT_AT_END)
            .expect("compress");
        let packed = out.get(..written).expect("written");
        let data = encode(packed);
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,i=5,o=z;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert!(order.is_none());
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=5;EFBIG:too big\x1b\\"[..]));
    }

    #[test]
    fn kitty_packed_parts() {
        use gtk4::gio::prelude::*;
        let mut k = Kitty::new();
        let raw: Vec<u8> = (0..40u8).collect();
        let mut out = vec![0u8; 128];
        let comp = gtk4::gio::ZlibCompressor::new(gtk4::gio::ZlibCompressorFormat::Zlib, 6);
        let (_res, read, written) = comp
            .convert(&raw[..], &mut out[..], gtk4::gio::ConverterFlags::INPUT_AT_END)
            .expect("compress");
        assert_eq!(read, raw.len());
        let packed = out.get(..written).expect("written");
        assert!(packed.len() > 8);
        let first = encode(packed.get(..8).expect("first"));
        let rest = encode(packed.get(8..).expect("rest"));
        let mut a = Vec::new();
        a.extend_from_slice(b"a=t,f=32,s=5,v=2,i=5,o=z,m=1;");
        a.extend_from_slice(&first);
        let (o1, _) = k.take(&a);
        assert!(o1.is_none());
        let mut b = Vec::new();
        b.extend_from_slice(b"m=0;");
        b.extend_from_slice(&rest);
        let (o2, ans) = k.take(&b);
        assert!(ans.is_some());
        match o2 {
            Some(Order::Keep { id: 5, picture }) => match picture.data {
                Data::Rgba(v) => assert_eq!(v, raw),
                _ => panic!("rgba"),
            },
            _ => panic!("keep"),
        }
    }

    #[test]
    fn kitty_pack_unknown() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,i=5,o=x;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        assert!(order.is_none());
        assert_eq!(ans.as_deref(), Some(&b"\x1b_Gi=5;EINVAL:not supported\x1b\\"[..]));
    }

    #[test]
    fn kitty_number_id() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=t,f=32,s=1,v=1,I=9;");
        payload.extend_from_slice(&data);
        let (order, ans) = k.take(&payload);
        let id = match order {
            Some(Order::Keep { id, .. }) => id,
            _ => panic!("keep"),
        };
        assert!(id >= 0x7000_0000);
        let ans = ans.expect("answer");
        let ans_str = String::from_utf8_lossy(&ans);
        assert!(ans_str.contains(&format!("i={}", id)));
        assert!(ans_str.contains("I=9"));
        let (order, ans) = k.take(b"a=p,I=9");
        assert!(ans.is_some());
        assert!(matches!(order, Some(Order::ShowKept { id: got, .. }) if got == id));
    }

    #[test]
    fn kitty_virtual() {
        let mut k = Kitty::new();
        let data = encode(b"\x01\x02\x03\x04");
        let mut payload = Vec::new();
        payload.extend_from_slice(b"a=T,f=32,s=1,v=1,i=5,U=1,c=2,r=3;");
        payload.extend_from_slice(&data);
        let (order, _) = k.take(&payload);
        match order {
            Some(Order::Virtual {
                id,
                placement,
                cols,
                rows,
                picture,
            }) => {
                assert_eq!(id, 5);
                assert_eq!(placement, 0);
                assert_eq!(cols, 2);
                assert_eq!(rows, 3);
                assert!(picture.is_some());
            }
            _ => panic!("virtual"),
        }
        let (order, _) = k.take(b"a=p,i=5,U=1,c=2,r=3");
        match order {
            Some(Order::Virtual {
                id,
                cols,
                rows,
                picture,
                ..
            }) => {
                assert_eq!(id, 5);
                assert_eq!(cols, 2);
                assert_eq!(rows, 3);
                assert!(picture.is_none());
            }
            _ => panic!("virtual"),
        }
    }

    #[test]
    fn kitty_delete_letters() {
        let mut k = Kitty::new();
        let cases: &[(&[u8], Option<crate::picplan::What>, bool)] = &[
            (b"a=d,d=a", Some(crate::picplan::What::All), false),
            (b"a=d,d=A", Some(crate::picplan::What::All), true),
            (
                b"a=d,d=i,i=5",
                Some(crate::picplan::What::Id {
                    id: 5,
                    placement: 0,
                }),
                false,
            ),
            (b"a=d,d=c", Some(crate::picplan::What::Cursor), false),
            (b"a=d,d=p,x=1,y=2", Some(crate::picplan::What::Cell(1, 2)), false),
            (
                b"a=d,d=q,x=1,y=2,z=3",
                Some(crate::picplan::What::CellZ(1, 2, 3)),
                false,
            ),
            (b"a=d,d=r,x=1,y=2", Some(crate::picplan::What::Range(1, 2)), false),
            (b"a=d,d=x,x=1", Some(crate::picplan::What::Column(1)), false),
            (b"a=d,d=y,y=2", Some(crate::picplan::What::Row(2)), false),
            (b"a=d,d=z,z=3", Some(crate::picplan::What::Z(3)), false),
            (b"a=d,d=f", None, false),
            (b"a=d,d=i", None, false),
        ];
        for (input, want, forget) in cases {
            let (order, _) = k.take(input);
            match want {
                Some(w) => assert_eq!(
                    order,
                    Some(Order::Delete {
                        what: *w,
                        forget: *forget
                    })
                ),
                None => assert!(order.is_none()),
            }
        }
    }

    #[test]
    fn fuzz_small() {
        let mut seed: u32 = 0x1234_5678;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let chars: &[u8] = b"q\"#!$?-~;0123456789,=:aTtpfmivIcrCqdoUxywhXYzoUn\x1b\\";
        for _ in 0..20_000 {
            let len = (next() % 40) as usize;
            let mut v = Vec::with_capacity(len);
            for _ in 0..len {
                let idx = (next() as usize) % chars.len();
                v.push(chars[idx]);
            }
            let _ = sixel(&v);
            let _ = iterm(&v);
            let mut k = Kitty::new();
            let _ = k.take(&v);
        }
    }
}
