//! Geometry of pictures in the terminal (pure).

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Part of a picture that is shown. All numbers are pixels of the picture; w or h 0 = up to the edge. Cut to the picture. None when nothing is left.
pub fn crop(pic: (u32, u32), x: u32, y: u32, w: u32, h: u32) -> Option<Rect> {
    if x >= pic.0 || y >= pic.1 {
        return None;
    }
    let ww = if w == 0 { pic.0 - x } else { w.min(pic.0 - x) };
    let hh = if h == 0 { pic.1 - y } else { h.min(pic.1 - y) };
    if ww == 0 || hh == 0 {
        return None;
    }
    Some(Rect {
        x: x as f64,
        y: y as f64,
        w: ww as f64,
        h: hh as f64,
    })
}

/// Where the WHOLE picture must be painted so that its part `part` fills `dst`: kx = dst.w / part.w, ky = dst.h / part.h; x = dst.x - part.x * kx, y likewise, w = pic.0 * kx, h = pic.1 * ky. The caller clips to `dst`. When part.w or part.h is not over 0: gives `dst`.
pub fn whole_for(pic: (f64, f64), part: Rect, dst: Rect) -> Rect {
    if !(part.w > 0.0) || !(part.h > 0.0) {
        return dst;
    }
    let kx = dst.w / part.w;
    let ky = dst.h / part.h;
    Rect {
        x: dst.x - part.x * kx,
        y: dst.y - part.y * ky,
        w: pic.0 * kx,
        h: pic.1 * ky,
    }
}

/// The common part of two rectangles, None when it is empty.
pub fn meet(a: Rect, b: Rect) -> Option<Rect> {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    if x2 > x1 && y2 > y1 {
        Some(Rect {
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        })
    } else {
        None
    }
}

/// The largest rectangle with the shape of `pic` inside a box of size `room` at (0, 0), in the middle of it.
pub fn inside(pic: (f64, f64), room: (f64, f64)) -> Rect {
    if !(pic.0 > 0.0 && pic.1 > 0.0 && room.0 > 0.0 && room.1 > 0.0) {
        return Rect::default();
    }
    let scale = (room.0 / pic.0).min(room.1 / pic.1);
    let w = pic.0 * scale;
    let h = pic.1 * scale;
    Rect {
        x: (room.0 - w) / 2.0,
        y: (room.1 - h) / 2.0,
        w,
        h,
    }
}

/// One piece to paint: the whole picture at `whole`, clipped to `clip`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub whole: Rect,
    pub clip: Rect,
}

/// A virtual placement: the picture lies `inside` a box of `cells` = (columns, rows) cells of size `cell` pixels.
/// A strip shows `n` cells of row `row` from column `from` of that box, its left upper corner is at the pixel `at` of the pane.
/// whole = inside(...) moved by at - (from * cell.0, row * cell.1); clip = meet(rectangle of the strip on the pane, whole).
/// None when row >= cells.1 or from >= cells.0, or the clip is empty. The strip is cut at the right edge of the box.
pub fn strip(
    pic: (f64, f64),
    cells: (u32, u32),
    cell: (f64, f64),
    row: u32,
    from: u32,
    n: i64,
    at: (f64, f64),
) -> Option<Tile> {
    if row >= cells.1 || from >= cells.0 {
        return None;
    }
    if !(cell.0 > 0.0 && cell.1 > 0.0) {
        return None;
    }
    if n <= 0 {
        return None;
    }
    let box_w = cells.0 as f64 * cell.0;
    let box_h = cells.1 as f64 * cell.1;
    let inner = inside(pic, (box_w, box_h));
    let whole = Rect {
        x: inner.x + at.0 - from as f64 * cell.0,
        y: inner.y + at.1 - row as f64 * cell.1,
        w: inner.w,
        h: inner.h,
    };
    let avail = (cells.0 - from) as f64;
    let width_cells = (n as f64).min(avail);
    if !(width_cells > 0.0) {
        return None;
    }
    let strip_rect = Rect {
        x: at.0,
        y: at.1,
        w: width_cells * cell.0,
        h: cell.1,
    };
    let clip = meet(strip_rect, whole)?;
    Some(Tile { whole, clip })
}

/// Cells of a picture where text was written later, as (row, column) from its left upper cell.
pub type Holes = std::collections::BTreeSet<(i64, i64)>;

/// `dst` without the holes. `origin` = pixel of the left upper cell (dst can start inside that cell). No holes: `vec![dst]`.
/// Rows of cells without a hole that lie below each other are ONE rectangle; a row with holes gives one rectangle for each run of cells without a hole.
/// Every rectangle is `meet` with dst; empty ones are left out. The order is from top to bottom, then left to right.
pub fn clips(dst: Rect, origin: (f64, f64), cell: (f64, f64), holes: &Holes) -> Vec<Rect> {
    if !(dst.w > 0.0 && dst.h > 0.0) {
        return Vec::new();
    }
    if holes.is_empty() {
        return vec![dst];
    }
    if !(cell.0 > 0.0 && cell.1 > 0.0) {
        return vec![dst];
    }

    let y0 = dst.y;
    let y1 = dst.y + dst.h;
    let r_min = ((y0 - origin.1) / cell.1).floor() as i64;
    let r_max = ((y1 - origin.1) / cell.1).ceil() as i64 - 1;
    if r_max < r_min {
        return Vec::new();
    }

    let mut by_row: std::collections::BTreeMap<i64, Vec<i64>> = std::collections::BTreeMap::new();
    for &(r, c) in holes {
        if r >= r_min && r <= r_max {
            by_row.entry(r).or_default().push(c);
        }
    }

    let mut out = Vec::new();
    let mut next_row = r_min;

    for (&r, cols) in &by_row {
        if r > next_row {
            let gap_y0 = (origin.1 + next_row as f64 * cell.1).max(dst.y);
            let gap_y1 = (origin.1 + r as f64 * cell.1).min(dst.y + dst.h);
            if gap_y1 > gap_y0 {
                out.push(Rect {
                    x: dst.x,
                    y: gap_y0,
                    w: dst.w,
                    h: gap_y1 - gap_y0,
                });
            }
        }

        let row_y0 = (origin.1 + r as f64 * cell.1).max(dst.y);
        let row_y1 = (origin.1 + (r + 1) as f64 * cell.1).min(dst.y + dst.h);
        if row_y1 > row_y0 {
            let mut blocked: Vec<(f64, f64)> = Vec::new();
            for &c in cols {
                let cx0 = origin.0 + c as f64 * cell.0;
                let cx1 = origin.0 + (c + 1) as f64 * cell.0;
                let bx0 = cx0.max(dst.x);
                let bx1 = cx1.min(dst.x + dst.w);
                if bx1 > bx0 {
                    blocked.push((bx0, bx1));
                }
            }
            blocked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let mut merged: Vec<(f64, f64)> = Vec::new();
            for (bx0, bx1) in blocked {
                if let Some(last) = merged.last_mut() {
                    if bx0 <= last.1 {
                        if bx1 > last.1 {
                            last.1 = bx1;
                        }
                        continue;
                    }
                }
                merged.push((bx0, bx1));
            }
            let mut cur = dst.x;
            let end = dst.x + dst.w;
            for (bx0, bx1) in merged {
                if bx0 > cur {
                    out.push(Rect {
                        x: cur,
                        y: row_y0,
                        w: bx0 - cur,
                        h: row_y1 - row_y0,
                    });
                }
                if bx1 > cur {
                    cur = bx1;
                }
            }
            if end > cur {
                out.push(Rect {
                    x: cur,
                    y: row_y0,
                    w: end - cur,
                    h: row_y1 - row_y0,
                });
            }
        }
        next_row = r.saturating_add(1);
    }

    if next_row <= r_max {
        let gap_y0 = (origin.1 + next_row as f64 * cell.1).max(dst.y);
        let gap_y1 = (origin.1 + (r_max + 1) as f64 * cell.1).min(dst.y + dst.h);
        if gap_y1 > gap_y0 {
            out.push(Rect {
                x: dst.x,
                y: gap_y0,
                w: dst.w,
                h: gap_y1 - gap_y0,
            });
        }
    }

    out
}

/// Remembers the text of the cells under a picture and finds cells where a program wrote later.
pub struct Watch {
    cols: i64,
    nrows: i64,
    rows: Vec<RowState>,
}

struct RowState {
    line: String,
    cells: Vec<String>,
}

/// Reads the text of the cells `from..to` of row `row`; all numbers count from the left upper cell of the picture. A cell that nobody wrote gives "".
pub type Read<'a> = &'a dyn Fn(i64, i64, i64) -> String;

impl Watch {
    /// `rows` at most 2000, `cols` at most 2000 (cut). Reads the present text (see `rebase`).
    pub fn new(rows: i64, cols: i64, read: Read) -> Watch {
        let rows = rows.clamp(0, 2000);
        let cols = cols.clamp(0, 2000);
        let mut w = Watch {
            cols,
            nrows: rows,
            rows: Vec::new(),
        };
        w.rebase(read);
        w
    }

    /// Take the present text as the ground state. For each row read(r, 0, cols); only when that is not "" also read each cell.
    pub fn rebase(&mut self, read: Read) {
        let mut rows = Vec::new();
        for r in 0..self.nrows {
            let line = read(r, 0, self.cols);
            let mut cells = Vec::new();
            if !line.is_empty() {
                for c in 0..self.cols {
                    cells.push(read(r, c, c + 1));
                }
            }
            rows.push(RowState { line, cells });
        }
        self.rows = rows;
    }

    /// Compare the rows `a..b` (cut to the picture) with what is remembered and change `holes`. True when `holes` changed.
    /// With `all` == true a cell that was "" and is only white space now is a hole when (a) a cell left of it in this row of the picture (index < c, new text) holds something else than white space, or (b) nothing but white space stands right of it: no cell with index > c in the picture part of the row holds something else than white space, and `read(r, cols, i64::MAX)` is "". Else it is no hole.
    pub fn look(
        &mut self,
        a: i64,
        b: i64,
        all: bool,
        read: Read,
        wide: &dyn Fn(&str) -> bool,
        holes: &mut Holes,
    ) -> bool {
        let n = self.rows.len() as i64;
        let a = a.clamp(0, n);
        let b = b.clamp(0, n);
        if a >= b {
            return false;
        }
        let mut changed = false;
        for r in a..b {
            let idx = r as usize;
            let line = read(r, 0, self.cols);
            if line == self.rows[idx].line {
                continue;
            }
            let old_cells = &self.rows[idx].cells;
            let mut new_cells = Vec::new();
            for c in 0..self.cols {
                let text = if line.is_empty() {
                    String::new()
                } else {
                    read(r, c, c + 1)
                };
                new_cells.push(text);
            }

            let mut right_checked = false;
            let mut right_empty = false;
            let mut prev_wide = false;

            for c in 0..self.cols {
                let text = new_cells.get(c as usize).map(|s| s.as_str()).unwrap_or("");
                let old = old_cells.get(c as usize).map(|s| s.as_str()).unwrap_or("");
                if !prev_wide {
                    let mut got_hole = false;
                    if text != old {
                        if all {
                            if old.is_empty() && text.chars().all(char::is_whitespace) {
                                let left_has_text = new_cells
                                    .iter()
                                    .take(c as usize)
                                    .any(|s| !s.chars().all(char::is_whitespace));
                                let right_has_text = new_cells
                                    .iter()
                                    .skip(c as usize + 1)
                                    .any(|s| !s.chars().all(char::is_whitespace));
                                if left_has_text {
                                    got_hole = true;
                                } else if !right_has_text {
                                    if !right_checked {
                                        right_checked = true;
                                        right_empty = read(r, self.cols, i64::MAX).is_empty();
                                    }
                                    if right_empty {
                                        got_hole = true;
                                    }
                                }
                            } else {
                                got_hole = true;
                            }
                        } else if !text.chars().all(char::is_whitespace) {
                            got_hole = true;
                        } else if holes.remove(&(r, c)) {
                            changed = true;
                        }
                    }
                    if got_hole {
                        if holes.insert((r, c)) {
                            changed = true;
                        }
                        if wide(text) && c + 1 < self.cols {
                            if holes.insert((r, c + 1)) {
                                changed = true;
                            }
                        }
                    }
                }
                prev_wide = !text.chars().all(char::is_whitespace) && wide(text);
            }
            self.rows[idx].line = line;
            if !self.rows[idx].line.is_empty() {
                self.rows[idx].cells = new_cells;
            } else {
                self.rows[idx].cells.clear();
            }
        }
        changed
    }
}

/// Which pictures a delete command means. Cells and rows on the screen count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    All,
    Id { id: u32, placement: u32 },
    Range(u32, u32),
    Cursor,
    Cell(u32, u32),
    CellZ(u32, u32, i32),
    Column(u32),
    Row(u32),
    Z(i32),
}

/// A picture on the screen: `row` absolute, `rows` and `cols` in cells (at least 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub id: u32,
    pub placement: u32,
    pub row: i64,
    pub col: i64,
    pub rows: i64,
    pub cols: i64,
    pub z: i32,
}

/// Does the command mean this picture? `top` = absolute row of the first row of the screen, `cursor` = (column, absolute row), both from 0.
pub fn hit(what: &What, s: &Spot, top: i64, cursor: (i64, i64)) -> bool {
    let last = s.row.saturating_add(s.rows).saturating_sub(1);
    let visible = last >= top;
    match *what {
        What::All => visible,
        What::Id { id, placement } => {
            s.id == id && (placement == 0 || s.placement == placement)
        }
        What::Range(a, b) => s.id >= a && s.id <= b && s.id > 0,
        What::Cursor => {
            visible
                && cursor.0 >= s.col
                && cursor.0 < s.col.saturating_add(s.cols)
                && cursor.1 >= s.row
                && cursor.1 <= last
        }
        What::Cell(x, y) => {
            if x == 0 || y == 0 {
                return false;
            }
            let col = x as i64 - 1;
            let row = top.saturating_add(y as i64 - 1);
            visible
                && col >= s.col
                && col < s.col.saturating_add(s.cols)
                && row >= s.row
                && row <= last
        }
        What::CellZ(x, y, z) => {
            if x == 0 || y == 0 {
                return false;
            }
            let col = x as i64 - 1;
            let row = top.saturating_add(y as i64 - 1);
            visible
                && s.z == z
                && col >= s.col
                && col < s.col.saturating_add(s.cols)
                && row >= s.row
                && row <= last
        }
        What::Column(x) => {
            if x == 0 {
                return false;
            }
            let col = x as i64 - 1;
            visible && col >= s.col && col < s.col.saturating_add(s.cols)
        }
        What::Row(y) => {
            if y == 0 {
                return false;
            }
            let row = top.saturating_add(y as i64 - 1);
            visible && row >= s.row && row <= last
        }
        What::Z(z) => visible && s.z == z,
    }
}

/// How far the row of a picture is above the cursor in whole lines, so that it can be found again after the lines wrapped in a new way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub lines: usize,
    pub extra: i64,
}

/// `hard(r)` = row r ends with a real line end (not a wrap). lines = number of hard rows r with row <= r < cursor. extra = row - (first row of its line); the first row of its line is found by going up while the row above is not hard and is >= first.
/// None when row > cursor, row < first, or cursor - row > 5000.
pub fn hold(row: i64, cursor: i64, first: i64, hard: &dyn Fn(i64) -> bool) -> Option<Hold> {
    if row > cursor || row < first || cursor.saturating_sub(row) > 5000 {
        return None;
    }
    let mut lines = 0usize;
    let mut r = row;
    while r < cursor {
        if hard(r) {
            lines = lines.saturating_add(1);
        }
        r = r.saturating_add(1);
    }
    let mut line_start = row;
    while line_start > first && !hard(line_start - 1) {
        line_start -= 1;
    }
    let extra = row - line_start;
    Some(Hold { lines, extra })
}

/// The row after the new wrap: go up from cursor - 1; the line of the picture starts below the hard row number lines + 1 (counted upwards from the cursor), or at `first` when there are only `lines` hard rows.
/// Then add `extra`, but not beyond the last row of that line (the last row of the line = the first hard row at or below its start, or the cursor row). None when there are fewer hard rows than `lines`, or after 20000 rows.
pub fn found(h: Hold, cursor: i64, first: i64, hard: &dyn Fn(i64) -> bool) -> Option<i64> {
    let mut r = cursor.saturating_sub(1);
    let mut seen = 0usize;
    let mut start = first;
    let mut found_start = false;
    let mut steps = 0usize;
    while r >= first && steps < 20000 {
        if hard(r) {
            seen = seen.saturating_add(1);
            if seen == h.lines.saturating_add(1) {
                start = r.saturating_add(1);
                found_start = true;
                break;
            }
        }
        r = r.saturating_sub(1);
        steps = steps.saturating_add(1);
    }
    if !found_start {
        if r >= first {
            return None;
        }
        if seen < h.lines {
            return None;
        }
        start = first;
    }
    let mut last = cursor;
    let mut rr = start;
    let mut steps2 = 0usize;
    while rr <= cursor && steps2 < 20000 {
        if hard(rr) {
            last = rr;
            break;
        }
        rr = rr.saturating_add(1);
        steps2 = steps2.saturating_add(1);
    }
    let out = start.saturating_add(h.extra);
    Some(out.min(last))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.001
    }

    fn rect_close(a: Rect, b: Rect) -> bool {
        close(a.x, b.x) && close(a.y, b.y) && close(a.w, b.w) && close(a.h, b.h)
    }

    #[test]
    fn crop_cases() {
        let whole = crop((100, 50), 0, 0, 0, 0);
        assert!(whole.map(|r| rect_close(r, Rect { x: 0.0, y: 0.0, w: 100.0, h: 50.0 })).unwrap_or(false));
        let part = crop((100, 50), 10, 5, 20, 10);
        assert!(part.map(|r| rect_close(r, Rect { x: 10.0, y: 5.0, w: 20.0, h: 10.0 })).unwrap_or(false));
        let edge = crop((100, 50), 90, 40, 20, 20);
        assert!(edge.map(|r| rect_close(r, Rect { x: 90.0, y: 40.0, w: 10.0, h: 10.0 })).unwrap_or(false));
        assert!(crop((100, 50), 100, 0, 10, 10).is_none());
    }

    #[test]
    fn whole_for_case() {
        let pic = (100.0, 50.0);
        let part = Rect { x: 50.0, y: 0.0, w: 50.0, h: 50.0 };
        let dst = Rect { x: 10.0, y: 20.0, w: 100.0, h: 100.0 };
        let r = whole_for(pic, part, dst);
        assert!(rect_close(r, Rect { x: -90.0, y: 20.0, w: 200.0, h: 100.0 }));
    }

    #[test]
    fn inside_case() {
        let r = inside((100.0, 50.0), (100.0, 100.0));
        assert!(rect_close(r, Rect { x: 0.0, y: 25.0, w: 100.0, h: 50.0 }));
    }

    #[test]
    fn strip_cases() {
        assert!(strip((100.0, 50.0), (4, 2), (10.0, 20.0), 2, 0, 1, (0.0, 0.0)).is_none());
        assert!(strip((100.0, 50.0), (4, 2), (10.0, 20.0), 0, 4, 1, (0.0, 0.0)).is_none());
        let t = strip((100.0, 50.0), (4, 2), (10.0, 20.0), 0, 1, 2, (5.0, 7.0));
        assert!(t.is_some());
        let mid = strip((100.0, 50.0), (10, 5), (10.0, 10.0), 2, 3, 4, (200.0, 300.0));
        let want = Tile {
            whole: Rect { x: 170.0, y: 280.0, w: 100.0, h: 50.0 },
            clip: Rect { x: 200.0, y: 300.0, w: 40.0, h: 10.0 },
        };
        assert!(mid.map(|t| rect_close(t.whole, want.whole) && rect_close(t.clip, want.clip)).unwrap_or(false));
    }

    #[test]
    fn clips_cases() {
        let dst = Rect { x: 0.0, y: 0.0, w: 30.0, h: 60.0 };
        let origin = (0.0, 0.0);
        let cell = (10.0, 20.0);
        let mut holes = Holes::new();
        let no = clips(dst, origin, cell, &holes);
        assert_eq!(no.len(), 1);
        holes.insert((1, 1));
        let with = clips(dst, origin, cell, &holes);
        assert_eq!(with.len(), 4);
        let want = [
            Rect { x: 0.0, y: 0.0, w: 30.0, h: 20.0 },
            Rect { x: 0.0, y: 20.0, w: 10.0, h: 20.0 },
            Rect { x: 20.0, y: 20.0, w: 10.0, h: 20.0 },
            Rect { x: 0.0, y: 40.0, w: 30.0, h: 20.0 },
        ];
        for (got, w) in with.iter().zip(want.iter()) {
            assert!(rect_close(*got, *w));
        }
    }

    fn fake_read(screen: &RefCell<Vec<Vec<String>>>, r: i64, from: i64, to: i64) -> String {
        let s = screen.borrow();
        let row = match s.get(r as usize) {
            Some(v) => v,
            None => return String::new(),
        };
        let mut last = 0usize;
        for (i, cell) in row.iter().enumerate() {
            if !cell.is_empty() {
                last = i + 1;
            }
        }
        let start = from.max(0) as usize;
        let end = if to == i64::MAX { last } else { (to.max(0) as usize).min(last) };
        let mut out = String::new();
        for c in start..end {
            if let Some(cell) = row.get(c) {
                out.push_str(cell);
            }
        }
        out
    }

    #[test]
    fn watch_cases() {
        let wide = |s: &str| s.chars().count() > 1;

        // letter over an empty cell, all = true: one hole at this cell
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        screen.borrow_mut()[0][0] = "x".to_string();
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert_eq!(holes.len(), 1);
        assert!(holes.contains(&(0, 0)));

        // space over an empty cell at the end of the row, all = true: hole
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        screen.borrow_mut()[0][2] = " ".to_string();
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(holes.contains(&(0, 2)));

        // a text right of the picture (screen has 6 columns, picture 3) that fills the row with " ": no hole
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        screen.borrow_mut()[0][3] = " ".to_string();
        screen.borrow_mut()[0][4] = " ".to_string();
        screen.borrow_mut()[0][5] = " ".to_string();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(holes.is_empty());

        // nothing changed: false
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["a".to_string(), "b".to_string(), "c".to_string()],
            vec!["d".to_string(), "e".to_string(), "f".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));

        // text that was there before and stays: no hole; replaced by "": hole with all = true
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["a".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(holes.is_empty());
        screen.borrow_mut()[0][0] = "".to_string();
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(holes.contains(&(0, 0)));

        // all = false: a letter gives a hole and true, blank again removes it and gives true, a second look gives false
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, false, &read, &wide, &mut holes));
        screen.borrow_mut()[0][1] = "x".to_string();
        assert!(w.look(0, 2, false, &read, &wide, &mut holes));
        assert!(holes.contains(&(0, 1)));
        screen.borrow_mut()[0][1] = "".to_string();
        assert!(w.look(0, 2, false, &read, &wide, &mut holes));
        assert!(!holes.contains(&(0, 1)));
        assert!(!w.look(0, 2, false, &read, &wide, &mut holes));

        // a wide text gives the holes (0,0) and (0,1)
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(), "".to_string(), "".to_string()],
            vec!["".to_string(), "".to_string(), "".to_string()],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        screen.borrow_mut()[0][0] = "ab".to_string();
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert!(holes.contains(&(0, 0)));
        assert!(holes.contains(&(0, 1)));

        // OVER in columns 2..6 of an empty row of 10 cells: the blanks 0 and 1 stay picture, holes 2..5
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(); 10],
            vec!["".to_string(); 10],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 10, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        for (i, ch) in ["O", "V", "E", "R"].iter().enumerate() {
            screen.borrow_mut()[0][2 + i] = ch.to_string();
        }
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert_eq!(holes.len(), 4);
        for c in 2..6 {
            assert!(holes.contains(&(0, c)));
        }

        // A B in columns 0..3: holes 0, 1, 2
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(); 10],
            vec!["".to_string(); 10],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 10, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        screen.borrow_mut()[0][0] = "A".to_string();
        screen.borrow_mut()[0][1] = " ".to_string();
        screen.borrow_mut()[0][2] = "B".to_string();
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert_eq!(holes.len(), 3);
        for c in 0..3 {
            assert!(holes.contains(&(0, c)));
        }

        // blanks over the whole empty row with nothing right of the picture: all cells
        let screen: RefCell<Vec<Vec<String>>> = RefCell::new(vec![
            vec!["".to_string(); 3],
            vec!["".to_string(); 3],
        ]);
        let read = |r: i64, from: i64, to: i64| fake_read(&screen, r, from, to);
        let mut w = Watch::new(2, 3, &read);
        let mut holes = Holes::new();
        assert!(!w.look(0, 2, true, &read, &wide, &mut holes));
        for c in 0..3 {
            screen.borrow_mut()[0][c] = " ".to_string();
        }
        assert!(w.look(0, 2, true, &read, &wide, &mut holes));
        assert_eq!(holes.len(), 3);
        for c in 0..3 {
            assert!(holes.contains(&(0, c)));
        }
    }

    #[test]
    fn hit_cases() {
        let s = Spot { id: 5, placement: 2, row: 10, col: 3, rows: 2, cols: 4, z: 7 };
        assert!(hit(&What::All, &s, 10, (0, 0)));
        assert!(hit(&What::Id { id: 5, placement: 0 }, &s, 0, (0, 0)));
        assert!(hit(&What::Range(1, 10), &s, 0, (0, 0)));
        assert!(hit(&What::Cursor, &s, 0, (4, 11)));
        assert!(hit(&What::Cell(4, 2), &s, 10, (0, 0)));
        assert!(hit(&What::CellZ(4, 2, 7), &s, 10, (0, 0)));
        assert!(hit(&What::Column(4), &s, 0, (0, 0)));
        assert!(hit(&What::Row(2), &s, 10, (0, 0)));
        assert!(hit(&What::Z(7), &s, 0, (0, 0)));
    }

    #[test]
    fn hold_found_cases() {
        // before (width 10): rows 0-1 one line (0 not hard, 1 hard), row 2 picture (hard), row 3 hard, rows 4-5 one line (4 not hard, 5 hard), cursor 6
        let before = |r: i64| r == 1 || r == 2 || r == 3 || r == 5;
        let h = hold(2, 6, 0, &before).unwrap_or(Hold { lines: 0, extra: 0 });
        assert_eq!(h.lines, 3);
        assert_eq!(h.extra, 0);
        // after (width 5): rows 0-3 one line (only 3 hard), row 4 picture (hard), row 5 hard, rows 6-9 one line (only 9 hard), cursor 10
        let after = |r: i64| r == 3 || r == 4 || r == 5 || r == 9;
        let f = found(h, 10, 0, &after);
        assert_eq!(f, Some(4));

        // picture line is the first line: before hold(0, 3, 0) with all hard gives lines 3; found with cursor 3 and all hard gives Some(0)
        let all_hard = |_r: i64| true;
        let h0 = hold(0, 3, 0, &all_hard).unwrap_or(Hold { lines: 0, extra: 0 });
        assert_eq!(h0.lines, 3);
        assert_eq!(h0.extra, 0);
        let f0 = found(h0, 3, 0, &all_hard);
        assert_eq!(f0, Some(0));
    }
}
