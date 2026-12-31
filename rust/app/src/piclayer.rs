//! Pictures of programs over the text of a pane: iTerm2 / kitty / sixel images
//! placed at absolute terminal rows, with the same row numbers as `badges.rs`.
//! The layer owns one `gtk4::Fixed` over the terminal, keeps shown pictures and
//! remembered pictures with an id, and enforces the per-pane and global byte
//! limits. It never panics on bad image data: a bad picture is simply not shown.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gtk4::gdk;
use gtk4::glib;
use gtk4::glib::object::ObjectType;
use gtk4::prelude::*;
use gtk4::{graphene, gsk};
use vte4::prelude::*;

use crate::picdec;
use crate::picmark;
use crate::picplan;

pub const MAX_SHOWN: usize = 60;
pub const MAX_KEPT: usize = 60;
pub const MAX_BYTES_PANE: usize = 96 << 20;
pub const MAX_BYTES_ALL: usize = 256 << 20;

const DEFAULT_CELL_W: f64 = 8.0;
const DEFAULT_CELL_H: f64 = 16.0;
const MAX_ROWS: i64 = 2000;

thread_local! {
    static TOTAL_BYTES: Cell<usize> = Cell::new(0);
    static PALETTES: RefCell<HashMap<usize, [u32; 16]>> = RefCell::new(HashMap::new());
}

/// Remember the 16 palette colours of a terminal (by its pointer).
pub fn note_palette(term: &vte4::Terminal, colours: &[gdk::RGBA]) {
    let mut arr = [0u32; 16];
    for (i, c) in colours.iter().take(16).enumerate() {
        let r = (c.red().clamp(0.0, 1.0) * 255.0).round() as u32;
        let g = (c.green().clamp(0.0, 1.0) * 255.0).round() as u32;
        let b = (c.blue().clamp(0.0, 1.0) * 255.0).round() as u32;
        arr[i] = (r << 16) | (g << 8) | b;
    }
    let key = term.as_ptr() as usize;
    PALETTES.with(|m| {
        let mut map = m.borrow_mut();
        if map.len() > 256 {
            map.clear();
        }
        map.insert(key, arr);
    });
}

fn palette_of(term: &vte4::Terminal) -> [u32; 16] {
    let key = term.as_ptr() as usize;
    PALETTES.with(|m| {
        let map = m.borrow();
        map.get(&key).copied().unwrap_or([u32::MAX; 16])
    })
}

/// Pure. The 256-colour palette as 0xRRGGBB. Unknown base colours are u32::MAX.
fn palette256(base: [u32; 16]) -> [u32; 256] {
    let mut out = [u32::MAX; 256];
    for i in 0..16 {
        out[i] = base[i];
    }
    let levels = [0u32, 95, 135, 175, 215, 255];
    for r in 0..6u32 {
        for g in 0..6u32 {
            for b in 0..6u32 {
                let idx = 16 + (r * 36 + g * 6 + b) as usize;
                out[idx] = (levels[r as usize] << 16) | (levels[g as usize] << 8) | levels[b as usize];
            }
        }
    }
    for i in 0..24u32 {
        let v = 8 + 10 * i;
        out[232 + i as usize] = (v << 16) | (v << 8) | v;
    }
    out
}

fn add_total(bytes: usize) {
    TOTAL_BYTES.with(|c| {
        let cur = c.get();
        c.set(cur.saturating_add(bytes));
    });
}

fn sub_total(bytes: usize) {
    TOTAL_BYTES.with(|c| {
        let cur = c.get();
        c.set(cur.saturating_sub(bytes));
    });
}

fn total_bytes() -> usize {
    TOTAL_BYTES.with(|c| c.get())
}

/// Pure. Size in pixels and in cells. `cell` = (width, height) of a cell,
/// `room` = columns from the cursor to the right edge, `cols_all` = columns of the pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub w: f64,
    pub h: f64,
    pub cols: i64,
    pub rows: i64,
}

pub fn fit(pic: (u32, u32), want: &picdec::Want, cell: (f64, f64), room: i64, cols_all: i64) -> Fit {
    let cw = if cell.0 > 0.0 { cell.0 } else { DEFAULT_CELL_W };
    let ch = if cell.1 > 0.0 { cell.1 } else { DEFAULT_CELL_H };
    let pw = pic.0 as f64;
    let ph = pic.1 as f64;
    if pw <= 0.0 || ph <= 0.0 {
        return Fit { w: 0.0, h: 0.0, cols: 1, rows: 1 };
    }

    let mut w;
    let mut h;

    if want.cols > 0 && want.rows > 0 {
        w = want.cols as f64 * cw;
        h = want.rows as f64 * ch;
    } else if want.cols > 0 {
        w = want.cols as f64 * cw;
        h = w * ph / pw;
    } else if want.rows > 0 {
        h = want.rows as f64 * ch;
        w = h * pw / ph;
    } else if want.px_w > 0 && want.px_h > 0 {
        w = want.px_w as f64;
        h = want.px_h as f64;
    } else if want.px_w > 0 {
        w = want.px_w as f64;
        h = w * ph / pw;
    } else if want.px_h > 0 {
        h = want.px_h as f64;
        w = h * pw / ph;
    } else if want.percent_w > 0 && cols_all > 0 {
        let cols = (cols_all as f64) * (want.percent_w as f64) / 100.0;
        w = cols * cw;
        h = w * ph / pw;
    } else {
        w = pw;
        h = ph;
    }

    if room > 0 {
        let max_w = room as f64 * cw;
        if w > max_w && w > 0.0 {
            let k = max_w / w;
            w *= k;
            h *= k;
        }
    }

    let max_h = MAX_ROWS as f64 * ch;
    if h > max_h && h > 0.0 {
        let k = max_h / h;
        w *= k;
        h *= k;
    }

    let cols = ((w / cw).ceil() as i64).max(1);
    let rows = ((h / ch).ceil() as i64).max(1);
    Fit { w, h, cols, rows }
}

/// Pure. The bytes that move the cursor after a picture that begins at column `col` (0 = first).
pub fn cursor_after(after: picdec::After, fit: &Fit, col: i64, cols_all: i64) -> Vec<u8> {
    match after {
        picdec::After::Stay => Vec::new(),
        picdec::After::LastRowStart => {
            let mut out = Vec::new();
            let n = (fit.rows - 1).max(0);
            for _ in 0..n {
                out.push(b'\n');
            }
            let c = (col + 1).max(1);
            out.extend_from_slice(format!("\x1b[{}G", c).as_bytes());
            out
        }
        picdec::After::LastRowEnd => {
            let mut out = Vec::new();
            let n = (fit.rows - 1).max(0);
            for _ in 0..n {
                out.push(b'\n');
            }
            let c = (col + fit.cols + 1).min(cols_all.max(1)).max(1);
            out.extend_from_slice(format!("\x1b[{}G", c).as_bytes());
            out
        }
    }
}

struct Pic {
    tex: gdk::Texture,
    part: picplan::Rect,
    row: i64,
    col: i64,
    cells_w: f64,
    cells_h: f64,
    look: picdec::Look,
    id: u32,
    second: bool,
    seq: u64,
    holes: picplan::Holes,
    watch: Option<picplan::Watch>,
    hold: Option<picplan::Hold>,
    visible: bool,
}

struct Virt {
    id: u32,
    placement: u32,
    cols: u32,
    rows: u32,
}

struct Kept {
    id: u32,
    texture: gdk::Texture,
}

pub struct Layer {
    fixed: gtk4::Fixed,
    below_overlay: gtk4::Overlay,
    canvas_above: gtk4::Picture,
    canvas_below: gtk4::Picture,
    term: vte4::Terminal,
    shown: RefCell<Vec<Pic>>,
    kept: RefCell<Vec<Kept>>,
    virt: RefCell<Vec<Virt>>,
    second: Cell<bool>,
    pending: Cell<bool>,
    destroyed: Cell<bool>,
    last_cols: Cell<i64>,
    last_cursor_row: Cell<i64>,
    marks: Cell<usize>,
    next_seq: Cell<u64>,
    dirty: Cell<bool>,
    counted: Cell<usize>,
    known: Arc<Mutex<Vec<u32>>>,
    active: Arc<AtomicBool>,
    painted_below: RefCell<Vec<(usize, picplan::Tile)>>,
    painted_above: RefCell<Vec<(usize, picplan::Tile)>>,
    painted_size: Cell<(i32, i32)>,
    me: Weak<Layer>,
}

/// Pure. How far the pictures move when the pane's column count changed (a wrap of the lines).
fn wrap_shift(last_cols: i64, cols: i64, last_row: i64, row: i64) -> i64 {
    if last_cols == 0 || last_cols == cols {
        0
    } else {
        row - last_row
    }
}

/// Pure. Does `new` cover `old` completely? Both are (row, col, cells_w, cells_h).
/// A tolerance of 0.01 cells is allowed on each edge.
fn covers(new: (i64, i64, f64, f64), old: (i64, i64, f64, f64)) -> bool {
    let tol = 0.01;
    let nr0 = new.0 as f64;
    let nr1 = new.0 as f64 + new.3;
    let nc0 = new.1 as f64;
    let nc1 = new.1 as f64 + new.2;
    let or0 = old.0 as f64;
    let or1 = old.0 as f64 + old.3;
    let oc0 = old.1 as f64;
    let oc1 = old.1 as f64 + old.2;
    nr0 <= or0 + tol && nr1 >= or1 - tol && nc0 <= oc0 + tol && nc1 >= oc1 - tol
}

fn texture_from_picture(p: picdec::Picture) -> Option<gdk::Texture> {
    if p.w == 0 || p.h == 0 {
        return None;
    }
    match p.data {
        picdec::Data::Rgba(bytes) => {
            let need = (p.w as usize).checked_mul(p.h as usize)?.checked_mul(4)?;
            if bytes.len() < need {
                return None;
            }
            let b = glib::Bytes::from_owned(bytes);
            let mt = gdk::MemoryTexture::new(
                p.w as i32,
                p.h as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &b,
                (p.w as usize) * 4,
            );
            Some(mt.upcast())
        }
        picdec::Data::File(bytes) => {
            let b = glib::Bytes::from_owned(bytes);
            let tex = gdk::Texture::from_bytes(&b).ok()?;
            if tex.width() != p.w as i32 || tex.height() != p.h as i32 {
                return None;
            }
            Some(tex)
        }
    }
}

fn make_canvas() -> gtk4::Picture {
    let pic = gtk4::Picture::new();
    pic.set_can_shrink(true);
    pic.set_content_fit(gtk4::ContentFit::Fill);
    pic.set_can_target(false);
    pic.set_can_focus(false);
    pic.set_visible(false);
    pic
}

impl Layer {
    pub fn new(term: &vte4::Terminal) -> Rc<Self> {
        let fixed = gtk4::Fixed::new();
        fixed.set_can_target(false);
        fixed.set_can_focus(false);
        fixed.set_halign(gtk4::Align::Fill);
        fixed.set_valign(gtk4::Align::Fill);
        fixed.set_overflow(gtk4::Overflow::Hidden);

        let below_overlay = gtk4::Overlay::new();
        below_overlay.set_can_target(false);
        below_overlay.set_can_focus(false);
        let below_area = gtk4::DrawingArea::new();
        below_area.set_can_target(false);
        below_area.set_can_focus(false);
        below_overlay.set_child(Some(&below_area));
        let below_fixed = gtk4::Fixed::new();
        below_fixed.set_can_target(false);
        below_fixed.set_can_focus(false);
        below_fixed.set_halign(gtk4::Align::Fill);
        below_fixed.set_valign(gtk4::Align::Fill);
        below_fixed.set_overflow(gtk4::Overflow::Hidden);
        below_overlay.add_overlay(&below_fixed);

        let canvas_above = make_canvas();
        let canvas_below = make_canvas();
        fixed.put(&canvas_above, 0.0, 0.0);
        below_fixed.put(&canvas_below, 0.0, 0.0);

        let rc = Rc::new_cyclic(|me| Layer {
            fixed,
            below_overlay,
            canvas_above,
            canvas_below,
            term: term.clone(),
            shown: RefCell::new(Vec::new()),
            kept: RefCell::new(Vec::new()),
            virt: RefCell::new(Vec::new()),
            second: Cell::new(false),
            pending: Cell::new(false),
            destroyed: Cell::new(false),
            last_cols: Cell::new(0),
            last_cursor_row: Cell::new(0),
            marks: Cell::new(0),
            next_seq: Cell::new(0),
            dirty: Cell::new(false),
            counted: Cell::new(0),
            known: Arc::new(Mutex::new(Vec::new())),
            active: Arc::new(AtomicBool::new(false)),
            painted_below: RefCell::new(Vec::new()),
            painted_above: RefCell::new(Vec::new()),
            painted_size: Cell::new((0, 0)),
            me: me.clone(),
        });

        {
            let weak = Rc::downgrade(&rc);
            below_area.connect_resize(move |_, _, _| {
                crate::crash::guard("piclayer_below_resize", || {
                    if let Some(l) = weak.upgrade() {
                        l.before_wrap();
                    }
                });
            });
        }

        if let Some(adj) = term.vadjustment() {
            let weak = Rc::downgrade(&rc);
            adj.connect_value_changed(move |_| {
                crate::crash::guard("piclayer_value_changed", || {
                    if let Some(l) = weak.upgrade() {
                        l.schedule_place();
                    }
                });
            });
        }

        {
            let weak = Rc::downgrade(&rc);
            term.connect_notify_local(Some("columns"), move |_, _| {
                crate::crash::guard("piclayer_columns", || {
                    if let Some(l) = weak.upgrade() {
                        l.schedule_place();
                    }
                });
            });
        }
        {
            let weak = Rc::downgrade(&rc);
            term.connect_notify_local(Some("rows"), move |_, _| {
                crate::crash::guard("piclayer_rows", || {
                    if let Some(l) = weak.upgrade() {
                        l.schedule_place();
                    }
                });
            });
        }
        {
            let weak = Rc::downgrade(&rc);
            term.connect_char_size_changed(move |_, _, _| {
                crate::crash::guard("piclayer_char_size", || {
                    if let Some(l) = weak.upgrade() {
                        l.schedule_place();
                    }
                });
            });
        }
        {
            let weak = Rc::downgrade(&rc);
            term.connect_cursor_moved(move |_| {
                crate::crash::guard("piclayer_cursor_moved", || {
                    if let Some(l) = weak.upgrade() {
                        l.on_cursor_moved();
                    }
                });
            });
        }
        {
            let weak = Rc::downgrade(&rc);
            term.connect_contents_changed(move |_| {
                crate::crash::guard("piclayer_contents", || {
                    if let Some(l) = weak.upgrade() {
                        l.on_contents_changed();
                    }
                });
            });
        }

        rc
    }

    fn on_contents_changed(&self) {
        if self.destroyed.get() {
            return;
        }
        if self.shown.borrow().is_empty() && self.virt.borrow().is_empty() {
            return;
        }
        self.dirty.set(true);
        self.schedule_place();
    }

    pub fn known(&self) -> Arc<Mutex<Vec<u32>>> {
        self.known.clone()
    }

    pub fn active(&self) -> Arc<AtomicBool> {
        self.active.clone()
    }

    fn publish(&self) {
        let ids: Vec<u32> = self.kept.borrow().iter().map(|k| k.id).collect();
        *self.known.lock().unwrap_or_else(|p| p.into_inner()) = ids;
        let act = !self.shown.borrow().is_empty() || !self.virt.borrow().is_empty();
        self.active.store(act, Ordering::Relaxed);
    }

    pub fn below(&self) -> &gtk4::Overlay {
        &self.below_overlay
    }

    fn on_cursor_moved(&self) {
        if self.destroyed.get() {
            return;
        }
        let last_cols = self.last_cols.get();
        if last_cols == 0 {
            let (_, row) = self.current_cursor();
            self.last_cursor_row.set(row);
            return;
        }
        if self.second.get() {
            return;
        }
        let cols = self.term.column_count() as i64;
        if cols != last_cols {
            return;
        }
        let has_first = self.shown.borrow().iter().any(|p| !p.second);
        if !has_first {
            return;
        }
        let (_, row) = self.current_cursor();
        self.last_cursor_row.set(row);
    }

    pub fn widget(&self) -> &gtk4::Fixed {
        &self.fixed
    }

    fn schedule_place(&self) {
        if self.destroyed.get() || self.pending.get() {
            return;
        }
        self.pending.set(true);
        let weak = self.me.clone();
        crate::timers::idle_add_local_once(move || {
            if let Some(l) = weak.upgrade() {
                l.pending.set(false);
                l.place();
            }
        });
    }

    fn drop_where(&self, gone: impl Fn(&Pic) -> bool) {
        {
            let mut v = self.shown.borrow_mut();
            let mut i = 0usize;
            while i < v.len() {
                if gone(&v[i]) {
                    v.remove(i);
                } else {
                    i += 1;
                }
            }
        }
        self.recount();
    }

    fn drop_kept_where(&self, gone: impl Fn(&Kept) -> bool) {
        {
            let mut v = self.kept.borrow_mut();
            let mut i = 0usize;
            while i < v.len() {
                if gone(&v[i]) {
                    v.remove(i);
                } else {
                    i += 1;
                }
            }
        }
        self.recount();
    }

    fn drop_virt_where(&self, gone: impl Fn(&Virt) -> bool) {
        {
            let mut v = self.virt.borrow_mut();
            let mut i = 0usize;
            while i < v.len() {
                if gone(&v[i]) {
                    v.remove(i);
                } else {
                    i += 1;
                }
            }
        }
    }

    fn remove_oldest_shown(&self) {
        {
            let mut v = self.shown.borrow_mut();
            if !v.is_empty() {
                v.remove(0);
            }
        }
        self.recount();
    }

    fn remove_oldest_kept(&self) {
        {
            let mut v = self.kept.borrow_mut();
            if !v.is_empty() {
                v.remove(0);
            }
        }
        self.recount();
    }

    fn remove_unused_kept(&self) -> bool {
        let used: Vec<u32> = {
            let mut v: Vec<u32> = self.shown.borrow().iter().map(|p| p.id).collect();
            v.extend(self.virt.borrow().iter().map(|x| x.id));
            v
        };
        let idx = {
            let kept = self.kept.borrow();
            kept.iter().position(|k| !used.contains(&k.id))
        };
        if let Some(i) = idx {
            self.kept.borrow_mut().remove(i);
            self.recount();
            true
        } else {
            false
        }
    }

    fn pane_bytes(&self) -> usize {
        let mut seen: Vec<usize> = Vec::new();
        let mut total = 0usize;
        for p in self.shown.borrow().iter() {
            let ptr = p.tex.as_ptr() as usize;
            if !seen.contains(&ptr) {
                seen.push(ptr);
                let w = p.tex.width().max(0) as usize;
                let h = p.tex.height().max(0) as usize;
                total = total.saturating_add(w.saturating_mul(h).saturating_mul(4));
            }
        }
        for k in self.kept.borrow().iter() {
            let ptr = k.texture.as_ptr() as usize;
            if !seen.contains(&ptr) {
                seen.push(ptr);
                let w = k.texture.width().max(0) as usize;
                let h = k.texture.height().max(0) as usize;
                total = total.saturating_add(w.saturating_mul(h).saturating_mul(4));
            }
        }
        total
    }

    fn recount(&self) {
        let new = self.pane_bytes();
        let old = self.counted.get();
        sub_total(old);
        add_total(new);
        self.counted.set(new);
    }

    fn texture_counted(&self, tex: &gdk::Texture) -> bool {
        let ptr = tex.as_ptr() as usize;
        self.shown.borrow().iter().any(|p| p.tex.as_ptr() as usize == ptr)
            || self.kept.borrow().iter().any(|k| k.texture.as_ptr() as usize == ptr)
    }

    fn enforce_limits(&self, new_bytes: usize) -> bool {
        while self.shown.borrow().len() >= MAX_SHOWN {
            self.remove_oldest_shown();
        }
        while self.kept.borrow().len() >= MAX_KEPT {
            self.remove_oldest_kept();
        }
        while self.pane_bytes().saturating_add(new_bytes) > MAX_BYTES_PANE {
            if !self.remove_unused_kept() {
                if !self.shown.borrow().is_empty() {
                    self.remove_oldest_shown();
                } else if !self.kept.borrow().is_empty() {
                    self.remove_oldest_kept();
                } else {
                    break;
                }
            }
        }
        while total_bytes().saturating_add(new_bytes) > MAX_BYTES_ALL {
            if !self.remove_unused_kept() {
                if !self.shown.borrow().is_empty() {
                    self.remove_oldest_shown();
                } else if !self.kept.borrow().is_empty() {
                    self.remove_oldest_kept();
                } else {
                    break;
                }
            }
        }
        self.pane_bytes().saturating_add(new_bytes) <= MAX_BYTES_PANE
            && total_bytes().saturating_add(new_bytes) <= MAX_BYTES_ALL
    }

    fn add_shown(&self, pic: Pic) {
        self.shown.borrow_mut().push(pic);
        self.recount();
    }

    fn add_kept(&self, k: Kept) {
        self.drop_kept_where(|old| old.id == k.id);
        self.kept.borrow_mut().push(k);
        self.recount();
    }

    fn current_cell(&self) -> (f64, f64) {
        let cw = self.term.char_width() as f64;
        let ch = self.term.char_height() as f64;
        if cw > 0.0 && ch > 0.0 {
            (cw, ch)
        } else {
            (DEFAULT_CELL_W, DEFAULT_CELL_H)
        }
    }

    fn current_cursor(&self) -> (i64, i64) {
        let (col, row) = self.term.cursor_position();
        (col as i64, row as i64)
    }

    fn text(&self, row: i64, a: i64, b: i64, cols: i64) -> String {
        let c1 = b.min(cols);
        if a >= c1 {
            return String::new();
        }
        match self.term.text_range_format(vte4::Format::Text, row, a, row, c1) {
            (Some(s), _) => s.to_string(),
            _ => String::new(),
        }
    }

    fn hard_end(&self, row: i64, memo: &RefCell<HashMap<i64, bool>>) -> bool {
        if let Some(v) = memo.borrow().get(&row) {
            return *v;
        }
        let text = match self
            .term
            .text_range_format(vte4::Format::Text, row, 0, row.saturating_add(1), 0)
        {
            (Some(s), _) => s.to_string(),
            _ => String::new(),
        };
        let v = text.ends_with('\n');
        memo.borrow_mut().insert(row, v);
        v
    }

    fn refit(&self, cols: i64) {
        let last_cols = self.last_cols.get();
        if last_cols == 0 {
            self.last_cols.set(cols);
            return;
        }
        if last_cols == cols {
            let mut shown = self.shown.borrow_mut();
            for p in shown.iter_mut() {
                p.hold = None;
            }
            return;
        }
        if self.second.get() {
            self.last_cols.set(cols);
            return;
        }
        let (_, cursor_row) = self.current_cursor();
        let first = crate::term::first_row(&self.term);
        let memo: RefCell<HashMap<i64, bool>> = RefCell::new(HashMap::new());
        let prev_row = self.last_cursor_row.get();
        let delta = wrap_shift(last_cols, cols, prev_row, cursor_row);

        struct Work {
            seq: u64,
            row: i64,
            col: i64,
            hold: Option<picplan::Hold>,
            watch: Option<picplan::Watch>,
        }
        let mut work: Vec<Work> = {
            let mut shown = self.shown.borrow_mut();
            let mut out = Vec::new();
            for p in shown.iter_mut() {
                if p.second {
                    continue;
                }
                out.push(Work {
                    seq: p.seq,
                    row: p.row,
                    col: p.col,
                    hold: p.hold.take(),
                    watch: p.watch.take(),
                });
            }
            out
        };
        for w in work.iter_mut() {
            let new_row = w
                .hold
                .and_then(|h| picplan::found(h, cursor_row, first, &|r| self.hard_end(r, &memo)))
                .unwrap_or(w.row + delta);
            w.row = new_row;
            if let Some(watch) = w.watch.as_mut() {
                let row = w.row;
                let col = w.col;
                let reader = move |r: i64, a: i64, b: i64| -> String {
                    let r0 = row.saturating_add(r);
                    let c0 = col.saturating_add(a);
                    let c1 = col.saturating_add(b).min(cols);
                    self.text(r0, c0, c1, cols)
                };
                watch.rebase(&reader);
            }
        }
        {
            let mut shown = self.shown.borrow_mut();
            for p in shown.iter_mut() {
                if p.second {
                    continue;
                }
                if let Some(w) = work.iter_mut().find(|x| x.seq == p.seq) {
                    p.row = w.row;
                    p.hold = None;
                    p.watch = w.watch.take();
                }
            }
        }
        self.last_cols.set(cols);
        self.last_cursor_row.set(cursor_row);
    }

    fn show_picture(
        &self,
        tex: &gdk::Texture,
        want: &picdec::Want,
        after: picdec::After,
        id: u32,
        keep: bool,
        look: picdec::Look,
    ) -> Vec<u8> {
        let (col, row) = self.current_cursor();
        let cols_all = self.term.column_count() as i64;
        let cell = self.current_cell();
        let px_w = tex.width().max(0) as u32;
        let px_h = tex.height().max(0) as u32;

        let part = match picplan::crop((px_w, px_h), look.part.0, look.part.1, look.part.2, look.part.3) {
            Some(r) => r,
            None => {
                let room = cols_all - col;
                let f = fit((px_w, px_h), want, cell, room, cols_all);
                return cursor_after(after, &f, col, cols_all);
            }
        };

        let part_w = part.w.round().max(1.0) as u32;
        let part_h = part.h.round().max(1.0) as u32;
        let mut room = cols_all - col;
        if look.over != picdec::Over::Replace && want.cols > 0 {
            room = 0;
        }
        let f = fit((part_w, part_h), want, cell, room, cols_all);

        let dx = if (look.dx as f64) < cell.0 { look.dx as f64 } else { 0.0 };
        let dy = if (look.dy as f64) < cell.1 { look.dy as f64 } else { 0.0 };

        let cells_w = f.w / cell.0;
        let cells_h = f.h / cell.1;
        let second = self.second.get();
        self.drop_where(|p| {
            p.second == second
                && p.look.z == look.z
                && covers((row, col, cells_w, cells_h), (p.row, p.col, p.cells_w, p.cells_h))
        });

        let bytes = if self.texture_counted(tex) {
            0
        } else {
            (px_w as usize)
                .saturating_mul(px_h as usize)
                .saturating_mul(4)
        };

        if self.enforce_limits(bytes) {
            let seq = self.next_seq.get();
            self.next_seq.set(seq.wrapping_add(1));
            let touch_cols = (cells_w + dx / cell.0).ceil() as i64;
            let touch_rows = (cells_h + dy / cell.1).ceil() as i64;
            let watch = if look.over != picdec::Over::Free && look.z >= 0 {
                let term = self.term.clone();
                let columns = cols_all;
                let reader = move |r: i64, a: i64, b: i64| -> String {
                    let r0 = row.saturating_add(r);
                    let c0 = col.saturating_add(a);
                    let c1 = col.saturating_add(b).min(columns);
                    if c0 >= c1 {
                        return String::new();
                    }
                    match term.text_range_format(vte4::Format::Text, r0, c0, r0, c1) {
                        (Some(s), _) => s.to_string(),
                        _ => String::new(),
                    }
                };
                Some(picplan::Watch::new(touch_rows, touch_cols, &reader))
            } else {
                None
            };
            let pic = Pic {
                tex: tex.clone(),
                part,
                row,
                col,
                cells_w,
                cells_h,
                look,
                id,
                second,
                seq,
                holes: picplan::Holes::new(),
                watch,
                hold: None,
                visible: false,
            };
            self.add_shown(pic);
            if keep && id != 0 {
                if self.enforce_limits(0) {
                    let k = Kept {
                        id,
                        texture: tex.clone(),
                    };
                    self.add_kept(k);
                }
            }
            self.last_cols.set(cols_all);
            self.place();
        }

        let mut f_after = f;
        if dx != 0.0 || dy != 0.0 {
            f_after.cols = ((f.w + dx) / cell.0).ceil() as i64;
            f_after.rows = ((f.h + dy) / cell.1).ceil() as i64;
        }
        cursor_after(after, &f_after, col, cols_all)
    }

    /// Does the order now, at the present cursor. Gives the bytes that VTE must get next.
    pub fn order(&self, order: picdec::Order) -> Vec<u8> {
        if self.destroyed.get() {
            return Vec::new();
        }
        let out = self.order_inner(order);
        self.publish();
        out
    }

    fn order_inner(&self, order: picdec::Order) -> Vec<u8> {
        match order {
            picdec::Order::Show { id, picture, want, after, keep, look } => {
                if id != 0 {
                    self.drop_where(|p| p.id == id);
                    self.drop_virt_where(|v| v.id == id);
                    self.drop_kept_where(|k| k.id == id);
                }
                let (col, _) = self.current_cursor();
                let cols_all = self.term.column_count() as i64;
                let cell = self.current_cell();
                let room = cols_all - col;
                let f = fit((picture.w, picture.h), &want, cell, room, cols_all);
                let tex = match texture_from_picture(picture) {
                    Some(t) => t,
                    None => return cursor_after(after, &f, col, cols_all),
                };
                self.show_picture(&tex, &want, after, id, keep, look)
            }
            picdec::Order::Keep { id, picture } => {
                self.drop_where(|p| p.id == id);
                self.drop_virt_where(|v| v.id == id);
                self.drop_kept_where(|k| k.id == id);
                let tex = match texture_from_picture(picture) {
                    Some(t) => t,
                    None => return Vec::new(),
                };
                let bytes = if self.texture_counted(&tex) {
                    0
                } else {
                    (tex.width().max(0) as usize)
                        .saturating_mul(tex.height().max(0) as usize)
                        .saturating_mul(4)
                };
                if self.enforce_limits(bytes) {
                    let k = Kept {
                        id,
                        texture: tex,
                    };
                    self.add_kept(k);
                }
                Vec::new()
            }
            picdec::Order::ShowKept { id, want, after, look } => {
                if look.placement != 0 {
                    let second = self.second.get();
                    self.drop_where(|p| p.second == second && p.id == id && p.look.placement == look.placement);
                }
                let found = {
                    let kept = self.kept.borrow();
                    kept.iter()
                        .find(|k| k.id == id)
                        .map(|k| k.texture.clone())
                };
                if let Some(tex) = found {
                    self.show_picture(&tex, &want, after, id, false, look)
                } else {
                    Vec::new()
                }
            }
            picdec::Order::Virtual { id, placement, cols, rows, picture } => {
                if let Some(p) = picture {
                    self.drop_where(|p| p.id == id);
                    self.drop_virt_where(|v| v.id == id);
                    self.drop_kept_where(|k| k.id == id);
                    let tex = match texture_from_picture(p) {
                        Some(t) => t,
                        None => return Vec::new(),
                    };
                    let bytes = if self.texture_counted(&tex) {
                        0
                    } else {
                        (tex.width().max(0) as usize)
                            .saturating_mul(tex.height().max(0) as usize)
                            .saturating_mul(4)
                    };
                    if self.enforce_limits(bytes) {
                        let k = Kept {
                            id,
                            texture: tex,
                        };
                        self.add_kept(k);
                    }
                }
                let has_kept = self.kept.borrow().iter().any(|k| k.id == id);
                if has_kept {
                    let mut v = self.virt.borrow_mut();
                    if let Some(existing) = v.iter_mut().find(|x| x.id == id && x.placement == placement) {
                        existing.cols = cols;
                        existing.rows = rows;
                    } else {
                        v.push(Virt { id, placement, cols, rows });
                        while v.len() > 60 {
                            v.remove(0);
                        }
                    }
                }
                Vec::new()
            }
            picdec::Order::Delete { what, forget } => {
                let second = self.second.get();
                let rows = self.term.row_count() as i64;
                let top = crate::term::rows_total(&self.term).1 as i64 - rows;
                let cursor = self.current_cursor();
                let mut dropped_ids: Vec<u32> = Vec::new();
                {
                    let mut v = self.shown.borrow_mut();
                    let mut i = 0usize;
                    while i < v.len() {
                        let p = &v[i];
                        if p.second == second {
                            let spot = picplan::Spot {
                                id: p.id,
                                placement: p.look.placement,
                                row: p.row,
                                col: p.col,
                                rows: p.cells_h.ceil() as i64,
                                cols: p.cells_w.ceil() as i64,
                                z: p.look.z,
                            };
                            if picplan::hit(&what, &spot, top, cursor) {
                                dropped_ids.push(p.id);
                                v.remove(i);
                                continue;
                            }
                        }
                        i += 1;
                    }
                }
                match what {
                    picplan::What::Id { id, placement } => {
                        self.drop_virt_where(|v| v.id == id && (placement == 0 || v.placement == placement));
                    }
                    picplan::What::Range(a, b) => {
                        self.drop_virt_where(|v| v.id >= a && v.id <= b);
                    }
                    _ => {}
                }
                if forget {
                    match what {
                        picplan::What::Id { id, placement } => {
                            if placement == 0 {
                                self.drop_kept_where(|k| k.id == id);
                            }
                        }
                        picplan::What::Range(a, b) => {
                            self.drop_kept_where(|k| k.id >= a && k.id <= b);
                        }
                        picplan::What::All => {
                            let used: Vec<u32> = {
                                let mut v: Vec<u32> = self.shown.borrow().iter().map(|p| p.id).collect();
                                v.extend(self.virt.borrow().iter().map(|x| x.id));
                                v
                            };
                            self.drop_kept_where(|k| !used.contains(&k.id));
                        }
                        _ => {}
                    }
                    let used: Vec<u32> = {
                        let mut v: Vec<u32> = self.shown.borrow().iter().map(|p| p.id).collect();
                        v.extend(self.virt.borrow().iter().map(|x| x.id));
                        v
                    };
                    self.drop_kept_where(|k| dropped_ids.contains(&k.id) && !used.contains(&k.id));
                }
                self.recount();
                self.schedule_place();
                Vec::new()
            }
            picdec::Order::EraseBelow => {
                let second = self.second.get();
                if second {
                    self.drop_where(|p| p.second);
                } else {
                    let cursor = self.current_cursor();
                    let top = cursor.1;
                    self.drop_where(|p| {
                        if p.second {
                            return false;
                        }
                        let spot = picplan::Spot {
                            id: p.id,
                            placement: p.look.placement,
                            row: p.row,
                            col: p.col,
                            rows: p.cells_h.ceil() as i64,
                            cols: p.cells_w.ceil() as i64,
                            z: p.look.z,
                        };
                        picplan::hit(&picplan::What::All, &spot, top, cursor)
                    });
                }
                self.schedule_place();
                Vec::new()
            }
        }
    }

    /// `CSI 2 J` / `CSI 3 J`.
    pub fn erase(&self, n: u32) {
        if self.destroyed.get() {
            return;
        }
        if n == 2 && self.second.get() {
            self.drop_where(|p| p.second);
        }
        if n == 3 {
            self.schedule_place();
            let weak = self.me.clone();
            crate::timers::timeout_add_local_once(std::time::Duration::from_millis(60), move || {
                if let Some(l) = weak.upgrade() {
                    l.schedule_place();
                }
            });
        } else {
            self.schedule_place();
        }
        self.publish();
    }

    /// The program went to the second screen (true) or back.
    pub fn screen(&self, second: bool) {
        if self.destroyed.get() {
            return;
        }
        self.second.set(second);
        self.last_cols.set(0);
        if !second {
            self.drop_where(|p| p.second);
        }
        self.schedule_place();
        self.publish();
    }

    /// Reset of the terminal, or the setting was switched off.
    pub fn clear(&self) {
        if self.destroyed.get() {
            return;
        }
        self.drop_where(|_| true);
        self.drop_kept_where(|_| true);
        self.drop_virt_where(|_| true);
        self.schedule_place();
        self.publish();
    }

    /// Called before the terminal wraps its lines: remember where each picture is held.
    pub fn before_wrap(&self) {
        if self.destroyed.get() {
            return;
        }
        if self.second.get() {
            return;
        }
        if self.shown.borrow().is_empty() {
            return;
        }
        let (_, cursor_row) = self.current_cursor();
        let first = crate::term::first_row(&self.term);
        let memo: RefCell<HashMap<i64, bool>> = RefCell::new(HashMap::new());
        let work: Vec<(u64, i64)> = {
            let shown = self.shown.borrow();
            shown
                .iter()
                .filter(|p| !p.second)
                .map(|p| (p.seq, p.row))
                .collect()
        };
        let holds: Vec<(u64, Option<picplan::Hold>)> = work
            .iter()
            .map(|(seq, row)| {
                (
                    *seq,
                    picplan::hold(*row, cursor_row, first, &|r| self.hard_end(r, &memo)),
                )
            })
            .collect();
        let mut shown = self.shown.borrow_mut();
        for p in shown.iter_mut() {
            if !p.second {
                if let Some((_, h)) = holds.iter().find(|(seq, _)| *seq == p.seq) {
                    p.hold = *h;
                }
            }
        }
    }

    /// Called after the terminal wrapped its lines: move pictures to their new rows.
    pub fn settle_width(&self) {
        if self.destroyed.get() {
            return;
        }
        let cols = self.term.column_count() as i64;
        self.refit(cols);
        self.schedule_place();
    }

    fn place(&self) {
        if self.destroyed.get() {
            return;
        }
        let cw = self.term.char_width() as f64;
        let ch = self.term.char_height() as f64;
        if cw <= 0.0 || ch <= 0.0 {
            self.hide_all();
            return;
        }
        let cols = self.term.column_count() as i64;
        let rows = self.term.row_count() as i64;
        if cols <= 0 || rows <= 0 {
            self.hide_all();
            return;
        }
        if self.shown.borrow().is_empty() && self.virt.borrow().is_empty() {
            self.last_cols.set(0);
            self.hide_all();
            return;
        }
        let top = crate::term::top_row(&self.term);
        let first = crate::term::first_row(&self.term);

        // Settle width work (without schedule_place).
        let last_cols = self.last_cols.get();
        if last_cols == 0 || last_cols != cols {
            self.refit(cols);
        }

        // Remove pictures whose last row is above the first row still in the scrollback.
        let before = self.shown.borrow().len();
        self.drop_where(|p| {
            let last = p.row + p.cells_h.ceil() as i64 - 1;
            last < first
        });
        if self.shown.borrow().len() != before {
            self.publish();
        }

        let second = self.second.get();

        // Text over a picture: update holes for visible pictures with a watch.
        if self.dirty.get() {
            struct Work {
                seq: u64,
                row: i64,
                col: i64,
                over: picdec::Over,
                watch: Option<picplan::Watch>,
                holes: picplan::Holes,
            }
            let mut work: Vec<Work> = {
                let mut shown = self.shown.borrow_mut();
                let mut out = Vec::new();
                for p in shown.iter_mut() {
                    if p.second != second {
                        continue;
                    }
                    let in_view = p.row as f64 + p.cells_h > top && (p.row as f64) < top + rows as f64;
                    if !in_view {
                        continue;
                    }
                    if p.watch.is_none() {
                        continue;
                    }
                    out.push(Work {
                        seq: p.seq,
                        row: p.row,
                        col: p.col,
                        over: p.look.over,
                        watch: p.watch.take(),
                        holes: std::mem::take(&mut p.holes),
                    });
                }
                out
            };
            for w in work.iter_mut() {
                if let Some(watch) = w.watch.as_mut() {
                    let term = self.term.clone();
                    let columns = cols;
                    let row = w.row;
                    let col = w.col;
                    let reader = move |r: i64, a: i64, b: i64| -> String {
                        let r0 = row.saturating_add(r);
                        let c0 = col.saturating_add(a);
                        let c1 = col.saturating_add(b).min(columns);
                        if c0 >= c1 {
                            return String::new();
                        }
                        match term.text_range_format(vte4::Format::Text, r0, c0, r0, c1) {
                            (Some(s), _) => s.to_string(),
                            _ => String::new(),
                        }
                    };
                    let wide = |text: &str| crate::ansi::width(text) == 2;
                    let a = (top - w.row as f64).floor() as i64;
                    let b = (top + rows as f64 - w.row as f64).ceil() as i64;
                    let all = w.over == picdec::Over::Replace;
                    watch.look(a, b, all, &reader, &wide, &mut w.holes);
                }
            }
            let mut shown = self.shown.borrow_mut();
            for p in shown.iter_mut() {
                if p.second != second {
                    continue;
                }
                if let Some(w) = work.iter_mut().find(|x| x.seq == p.seq) {
                    p.watch = w.watch.take();
                    p.holes = std::mem::take(&mut w.holes);
                }
            }
            self.dirty.set(false);
        }

        // Build tiles.
        let mut below_tiles: Vec<(i32, u64, usize, picplan::Tile)> = Vec::new();
        let mut above_tiles: Vec<(i32, u64, usize, picplan::Tile)> = Vec::new();
        {
            let mut shown = self.shown.borrow_mut();
            for p in shown.iter_mut() {
                let visible = p.second == second;
                let in_view = visible
                    && p.row as f64 + p.cells_h > top
                    && (p.row as f64) < top + rows as f64;
                p.visible = in_view;
                if !in_view {
                    continue;
                }
                let origin = (
                    (p.col as f64 * cw).round(),
                    ((p.row as f64 - top) * ch).round(),
                );
                let dx = if (p.look.dx as f64) < cw { p.look.dx as f64 } else { 0.0 };
                let dy = if (p.look.dy as f64) < ch { p.look.dy as f64 } else { 0.0 };
                let dst = picplan::Rect {
                    x: origin.0 + dx,
                    y: origin.1 + dy,
                    w: p.cells_w * cw,
                    h: p.cells_h * ch,
                };
                let tex_w = p.tex.width().max(0) as f64;
                let tex_h = p.tex.height().max(0) as f64;
                let whole = picplan::whole_for((tex_w, tex_h), p.part, dst);
                let clips = picplan::clips(dst, origin, (cw, ch), &p.holes);
                for clip in clips {
                    let tile = picplan::Tile { whole, clip };
                    let ptr = p.tex.as_ptr() as usize;
                    if p.look.z < 0 {
                        below_tiles.push((p.look.z, p.seq, ptr, tile));
                    } else {
                        above_tiles.push((p.look.z, p.seq, ptr, tile));
                    }
                }
            }
        }

        // Marks (virtual pictures) into the above canvas, before the others.
        let mut mark_tiles: Vec<(i32, u64, usize, picplan::Tile)> = Vec::new();
        self.marks.set(0);
        if !self.virt.borrow().is_empty() {
            let base = palette_of(&self.term);
            let palette = palette256(base);
            let width = |c: char| crate::ansi::width(c.encode_utf8(&mut [0u8; 4]));
            let start = top.floor() as i64;
            let end = (top + rows as f64).ceil() as i64;
            for r in start..=end {
                let text = match self.term.text_range_format(vte4::Format::Text, r, 0, r, cols) {
                    (Some(s), _) => s.to_string(),
                    _ => String::new(),
                };
                if !text.contains(picmark::MARK) {
                    continue;
                }
                let html = match self.term.text_range_format(vte4::Format::Html, r, 0, r, cols) {
                    (Some(s), _) => s.to_string(),
                    _ => String::new(),
                };
                let marks = picmark::marks_of_html(&html, &width);
                let strips = picmark::strips(&marks);
                for strip in strips {
                    let ids = picmark::ids_of(strip.colour, strip.high, &palette);
                    let mut chosen: Option<(u32, u32, u32)> = None;
                    for id in ids {
                        let virt = {
                            let v = self.virt.borrow();
                            v.iter().find(|x| x.id == id).map(|x| (x.cols, x.rows))
                        };
                        if let Some((vc, vr)) = virt {
                            let has_tex = self.kept.borrow().iter().any(|k| k.id == id);
                            if has_tex {
                                chosen = Some((id, vc, vr));
                                break;
                            }
                        }
                    }
                    if let Some((id, vc, vr)) = chosen {
                        let tex = {
                            let kept = self.kept.borrow();
                            kept.iter().find(|k| k.id == id).map(|k| k.texture.clone())
                        };
                        if let Some(tex) = tex {
                            let tw = tex.width().max(0) as f64;
                            let th = tex.height().max(0) as f64;
                            let box_cols = if vc == 0 { (tw / cw).ceil() as u32 } else { vc };
                            let box_rows = if vr == 0 { (th / ch).ceil() as u32 } else { vr };
                            let at = (
                                (strip.cell as f64 * cw).round(),
                                ((r as f64 - top) * ch).round(),
                            );
                            if let Some(tile) = picplan::strip(
                                (tw, th),
                                (box_cols, box_rows),
                                (cw, ch),
                                strip.row,
                                strip.from,
                                strip.n,
                                at,
                            ) {
                                let ptr = tex.as_ptr() as usize;
                                mark_tiles.push((0, 0, ptr, tile));
                                self.marks.set(self.marks.get() + 1);
                            }
                        }
                    }
                }
            }
        }

        below_tiles.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        above_tiles.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        let mut all_above = mark_tiles;
        all_above.extend(above_tiles);

        let below_list: Vec<(usize, picplan::Tile)> = below_tiles.into_iter().map(|(_, _, p, t)| (p, t)).collect();
        let above_list: Vec<(usize, picplan::Tile)> = all_above.into_iter().map(|(_, _, p, t)| (p, t)).collect();

        self.paint_canvas(&self.canvas_below, &self.painted_below, &below_list, false);
        self.paint_canvas(&self.canvas_above, &self.painted_above, &above_list, true);
    }

    fn paint_canvas(
        &self,
        canvas: &gtk4::Picture,
        painted: &RefCell<Vec<(usize, picplan::Tile)>>,
        list: &[(usize, picplan::Tile)],
        above: bool,
    ) {
        let w = self.term.width().max(1);
        let h = self.term.height().max(1);
        let size = (w, h);
        let size_changed = self.painted_size.get() != size;
        let differs = {
            let p = painted.borrow();
            p.len() != list.len()
                || p.iter().zip(list.iter()).any(|(a, b)| {
                    a.0 != b.0
                        || (a.1.whole.x - b.1.whole.x).abs() > 0.01
                        || (a.1.whole.y - b.1.whole.y).abs() > 0.01
                        || (a.1.whole.w - b.1.whole.w).abs() > 0.01
                        || (a.1.whole.h - b.1.whole.h).abs() > 0.01
                        || (a.1.clip.x - b.1.clip.x).abs() > 0.01
                        || (a.1.clip.y - b.1.clip.y).abs() > 0.01
                        || (a.1.clip.w - b.1.clip.w).abs() > 0.01
                        || (a.1.clip.h - b.1.clip.h).abs() > 0.01
                })
        };
        if !differs && !size_changed {
            return;
        }
        if list.is_empty() {
            if canvas.is_visible() {
                canvas.set_visible(false);
            }
            canvas.set_paintable(None::<&gdk::Paintable>);
            painted.borrow_mut().clear();
            if above {
                self.painted_size.set(size);
            }
            return;
        }
        let snapshot = gtk4::Snapshot::new();
        for (ptr, tile) in list {
            let tex = self.find_texture(*ptr);
            if let Some(tex) = tex {
                let clip = graphene::Rect::new(
                    tile.clip.x as f32,
                    tile.clip.y as f32,
                    tile.clip.w as f32,
                    tile.clip.h as f32,
                );
                let whole = graphene::Rect::new(
                    tile.whole.x as f32,
                    tile.whole.y as f32,
                    tile.whole.w as f32,
                    tile.whole.h as f32,
                );
                let tex_w = tex.width() as f64;
                let tex_h = tex.height() as f64;
                let filter = if tile.whole.w < tex_w || tile.whole.h < tex_h {
                    gsk::ScalingFilter::Trilinear
                } else {
                    gsk::ScalingFilter::Linear
                };
                snapshot.push_clip(&clip);
                snapshot.append_scaled_texture(&tex, filter, &whole);
                snapshot.pop();
            }
        }
        let paintable = snapshot.to_paintable(Some(&graphene::Size::new(w as f32, h as f32)));
        canvas.set_size_request(w, h);
        canvas.set_paintable(paintable.as_ref());
        if !canvas.is_visible() {
            canvas.set_visible(true);
        }
        *painted.borrow_mut() = list.to_vec();
        if above {
            self.painted_size.set(size);
        }
    }

    fn find_texture(&self, ptr: usize) -> Option<gdk::Texture> {
        for p in self.shown.borrow().iter() {
            if p.tex.as_ptr() as usize == ptr {
                return Some(p.tex.clone());
            }
        }
        for k in self.kept.borrow().iter() {
            if k.texture.as_ptr() as usize == ptr {
                return Some(k.texture.clone());
            }
        }
        None
    }

    fn hide_all(&self) {
        if self.canvas_below.is_visible() {
            self.canvas_below.set_visible(false);
        }
        if self.canvas_above.is_visible() {
            self.canvas_above.set_visible(false);
        }
        self.canvas_below.set_paintable(None::<&gdk::Paintable>);
        self.canvas_above.set_paintable(None::<&gdk::Paintable>);
        self.painted_below.borrow_mut().clear();
        self.painted_above.borrow_mut().clear();
        self.painted_size.set((0, 0));
    }

    pub fn state_line(&self) -> String {
        let (shown_len, visible, kept_len, bytes, newest) = {
            let shown = self.shown.borrow();
            let kept = self.kept.borrow();
            let visible = shown.iter().filter(|p| p.visible).count();
            let bytes = self.pane_bytes();
            let newest = shown.last().map(|p| {
                (
                    p.row,
                    p.col,
                    p.cells_w,
                    p.cells_h,
                    p.tex.width().max(0) as u32,
                    p.tex.height().max(0) as u32,
                    p.look.z,
                    p.holes.len(),
                )
            });
            (shown.len(), visible, kept.len(), bytes, newest)
        };
        let kb = bytes / 1024;
        let (row, col, cells, y, last, z, holes) = match newest {
            Some((row, col, cw_cells, ch_cells, px_w, px_h, z, holes)) => {
                let y = ((row as f64 - crate::term::top_row(&self.term)) * self.term.char_height() as f64).round() as i64;
                (
                    row,
                    col,
                    format!("{}x{}", cw_cells.round() as i64, ch_cells.round() as i64),
                    y,
                    format!("{}x{}", px_w, px_h),
                    z,
                    holes,
                )
            }
            None => (-1, -1, "-".to_string(), 0, "-".to_string(), 0, 0),
        };
        let below = self.painted_below.borrow().len();
        let above = self.painted_above.borrow().len();
        let virt = self.virt.borrow().len();
        let marks = self.marks.get();
        format!(
            "PICS shown={} visible={} kept={} kb={} row={} col={} cells={} y={} last={} z={} holes={} below={} above={} virt={} marks={}",
            shown_len,
            visible,
            kept_len,
            kb,
            row,
            col,
            cells,
            y,
            last,
            z,
            holes,
            below,
            above,
            virt,
            marks
        )
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.destroyed.set(true);
        sub_total(self.counted.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_tables() {
        let cell = (8.0, 16.0);
        let mut wrong = Vec::new();
        let cases: Vec<((u32, u32), picdec::Want, i64, i64, Fit)> = vec![
            (
                (100, 50),
                picdec::Want { cols: 10, rows: 5, ..Default::default() },
                80,
                80,
                Fit { w: 80.0, h: 80.0, cols: 10, rows: 5 },
            ),
            (
                (100, 50),
                picdec::Want { cols: 10, rows: 0, ..Default::default() },
                80,
                80,
                Fit { w: 80.0, h: 40.0, cols: 10, rows: 3 },
            ),
            (
                (100, 50),
                picdec::Want { cols: 0, rows: 5, ..Default::default() },
                80,
                80,
                Fit { w: 160.0, h: 80.0, cols: 20, rows: 5 },
            ),
            (
                (100, 50),
                picdec::Want { px_w: 40, px_h: 20, ..Default::default() },
                80,
                80,
                Fit { w: 40.0, h: 20.0, cols: 5, rows: 2 },
            ),
            (
                (100, 50),
                picdec::Want { px_w: 40, px_h: 0, ..Default::default() },
                80,
                80,
                Fit { w: 40.0, h: 20.0, cols: 5, rows: 2 },
            ),
            (
                (100, 50),
                picdec::Want { percent_w: 50, ..Default::default() },
                80,
                80,
                Fit { w: 320.0, h: 160.0, cols: 40, rows: 10 },
            ),
            (
                (100, 50),
                picdec::Want::default(),
                80,
                80,
                Fit { w: 100.0, h: 50.0, cols: 13, rows: 4 },
            ),
            (
                (100, 50),
                picdec::Want { cols: 10, rows: 0, ..Default::default() },
                5,
                80,
                Fit { w: 40.0, h: 20.0, cols: 5, rows: 2 },
            ),
        ];
        for (pic, want, room, cols_all, expected) in cases {
            let got = fit(pic, &want, cell, room, cols_all);
            if got != expected {
                wrong.push(format!("{:?} {:?} -> {:?} != {:?}", pic, want, got, expected));
            }
        }
        assert!(wrong.is_empty(), "wrong fit rows: {:#?}", wrong);
    }

    #[test]
    fn cursor_after_tables() {
        let f = Fit { w: 80.0, h: 48.0, cols: 10, rows: 3 };
        let mut wrong = Vec::new();
        let cases: Vec<(picdec::After, i64, i64, Vec<u8>)> = vec![
            (picdec::After::Stay, 0, 80, Vec::new()),
            (picdec::After::LastRowStart, 0, 80, b"\n\n\x1b[1G".to_vec()),
            (picdec::After::LastRowStart, 4, 80, b"\n\n\x1b[5G".to_vec()),
            (picdec::After::LastRowEnd, 0, 80, b"\n\n\x1b[11G".to_vec()),
            (picdec::After::LastRowEnd, 75, 80, b"\n\n\x1b[80G".to_vec()),
        ];
        for (after, col, cols_all, expected) in cases {
            let got = cursor_after(after, &f, col, cols_all);
            if got != expected {
                wrong.push(format!("{:?} col={} -> {:?} != {:?}", after, col, got, expected));
            }
        }
        assert!(wrong.is_empty(), "wrong cursor_after rows: {:#?}", wrong);
    }

    #[test]
    fn wrap_shift_tables() {
        let mut wrong = Vec::new();
        let cases: Vec<(i64, i64, i64, i64, i64)> = vec![
            (0, 80, 0, 2, 0),
            (80, 80, 0, 2, 0),
            (80, 40, 0, 2, 2),
            (80, 40, 5, 5, 0),
            (80, 40, 5, 3, -2),
        ];
        for (last_cols, cols, last_row, row, expected) in cases {
            let got = wrap_shift(last_cols, cols, last_row, row);
            if got != expected {
                wrong.push(format!(
                    "wrap_shift({}, {}, {}, {}) -> {} != {}",
                    last_cols, cols, last_row, row, got, expected
                ));
            }
        }
        assert!(wrong.is_empty(), "wrong wrap_shift rows: {:#?}", wrong);
    }

    #[test]
    fn covers_tables() {
        let mut wrong = Vec::new();
        let cases: Vec<((i64, i64, f64, f64), (i64, i64, f64, f64), bool)> = vec![
            // exact same box
            ((0, 0, 10.0, 5.0), (0, 0, 10.0, 5.0), true),
            // strictly larger
            ((0, 0, 12.0, 6.0), (1, 1, 10.0, 4.0), true),
            // smaller in width
            ((0, 0, 8.0, 5.0), (0, 0, 10.0, 5.0), false),
            // smaller in height
            ((0, 0, 10.0, 4.0), (0, 0, 10.0, 5.0), false),
            // starts below
            ((1, 0, 10.0, 5.0), (0, 0, 10.0, 5.0), false),
            // starts right
            ((0, 1, 10.0, 5.0), (0, 0, 10.0, 5.0), false),
            // within tolerance
            ((0, 0, 10.0, 5.0), (0, 0, 10.005, 5.0), true),
        ];
        for (new, old, expected) in cases {
            let got = covers(new, old);
            if got != expected {
                wrong.push(format!("{:?} covers {:?} -> {} != {}", new, old, got, expected));
            }
        }
        assert!(wrong.is_empty(), "wrong covers rows: {:#?}", wrong);
    }

    #[test]
    fn palette_tables() {
        let mut base = [0u32; 16];
        base[0] = 0x000000;
        base[1] = 0xcd0000;
        base[2] = 0x00cd00;
        base[3] = 0xcdcd00;
        base[4] = 0x0000ee;
        base[5] = 0xcd00cd;
        base[6] = 0x00cdcd;
        base[7] = 0xe5e5e5;
        base[8] = 0x7f7f7f;
        base[9] = 0xff0000;
        base[10] = 0x00ff00;
        base[11] = 0xffff00;
        base[12] = 0x5c5cff;
        base[13] = 0xff00ff;
        base[14] = 0x00ffff;
        base[15] = 0xffffff;
        let p = palette256(base);
        let mut wrong = Vec::new();
        if p[0] != 0x000000 {
            wrong.push(format!("p[0] = {:06x}", p[0]));
        }
        if p[1] != 0xcd0000 {
            wrong.push(format!("p[1] = {:06x}", p[1]));
        }
        if p[16] != 0x000000 {
            wrong.push(format!("p[16] = {:06x}", p[16]));
        }
        if p[17] != 0x00005f {
            wrong.push(format!("p[17] = {:06x}", p[17]));
        }
        if p[231] != 0xffffff {
            wrong.push(format!("p[231] = {:06x}", p[231]));
        }
        if p[232] != 0x080808 {
            wrong.push(format!("p[232] = {:06x}", p[232]));
        }
        if p[255] != 0xeeeeee {
            wrong.push(format!("p[255] = {:06x}", p[255]));
        }
        assert!(wrong.is_empty(), "wrong palette rows: {:#?}", wrong);
    }

    #[test]
    fn palette_unknown() {
        let base = [u32::MAX; 16];
        let p = palette256(base);
        assert_eq!(p[0], u32::MAX);
        assert_eq!(p[15], u32::MAX);
        assert_eq!(p[16], 0x000000);
        let mut real = [u32::MAX; 16];
        real[0] = 0x000000;
        let q = palette256(real);
        assert_eq!(q[0], 0x000000);
    }
}
