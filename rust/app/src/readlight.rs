//! Reading light: dim the bright parts of the sky behind text.
//! Part of the window: works on the `State` of main.rs.

use super::*;
use vte4::TerminalExt;

thread_local! {
    static WATCH: RefCell<Option<Watch>> = RefCell::new(None);
}

struct Watch {
    last_ms: Option<u64>,
    pending: bool,
}

impl Watch {
    /// Ask for a measure at `now_ms`. None when a timer is already waiting, else the wait in ms.
    fn ask(&mut self, now_ms: u64) -> Option<u64> {
        if self.pending {
            return None;
        }
        let since = self.last_ms.map(|t| now_ms.saturating_sub(t));
        let wait = next_wait(since);
        self.pending = true;
        Some(wait)
    }

    /// The timer has fired: no timer waits any more, and the last measure was at `now_ms`.
    fn done(&mut self, now_ms: u64) {
        self.pending = false;
        self.last_ms = Some(now_ms);
    }
}

/// How long to wait before the next measure, in ms. 80 when nothing was measured for 250 ms or more
/// (or never), else the time left to 250 but at least 80.
fn next_wait(since_last_ms: Option<u64>) -> u64 {
    match since_last_ms {
        Some(ms) if ms < 250 => (250 - ms).max(80),
        _ => 80,
    }
}

/// Measure the active tab 80 ms after output, and not again before 250 ms have passed.
pub(crate) fn watch(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let weak = Rc::downgrade(state);
    term.widget().connect_contents_changed(move |_| {
        crate::crash::guard("contents_changed", || {
            let now = gtk4::glib::monotonic_time() as u64 / 1000;
            let wait = WATCH.with(|cell| {
                let mut slot = cell.borrow_mut();
                let w = slot.get_or_insert(Watch { last_ms: None, pending: false });
                w.ask(now)
            });
            let Some(wait) = wait else { return; };
            let weak2 = weak.clone();
            crate::timers::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
                WATCH.with(|cell| {
                    if let Some(w) = cell.borrow_mut().as_mut() {
                        w.done(gtk4::glib::monotonic_time() as u64 / 1000);
                    }
                });
                let Some(st) = weak2.upgrade() else { return; };
                measure_and_apply(&st);
            });
        });
    });
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Pure: given the length in cells of each visible row (0 = blank) and the
/// terminal width in cells, return (strength, first, last, longest).
pub fn fill_of(rows: &[usize], cols: usize) -> (f64, usize, usize, usize) {
    let n = rows.len();
    if n == 0 || cols == 0 {
        return (0.0, 0, 0, 0);
    }
    let mut nonblank = 0usize;
    let mut first = usize::MAX;
    let mut last = 0usize;
    let mut longest = 0usize;
    for (i, &len) in rows.iter().enumerate() {
        if len > 0 {
            nonblank += 1;
            if first == usize::MAX {
                first = i;
            }
            last = i;
            if len > longest {
                longest = len;
            }
        }
    }
    if nonblank == 0 {
        return (0.0, 0, 0, 0);
    }
    // The veil lies only around the text. So a few lines are enough for the full strength: what counts is that
    // this text can be read, not how much of the window it fills. A lone prompt keeps the whole sky.
    let wide = 0.88 + 0.12 * (longest as f64 / cols as f64).min(1.0);
    let strength = smoothstep(0.5, 5.0, nonblank as f64) * wide * 0.85;
    (strength, first, last, longest)
}

/// Measure the active tab and push the veil to the sky.
/// Reading 60 rows costs under 1 ms: one text_range_format per visible row.
pub(crate) fn measure_and_apply(state: &Rc<RefCell<State>>) {
    let (sky, cfg_on, visible) = {
        let s = state.borrow();
        (
            s.sky.clone(),
            s.cfg.reading_light,
            s.window.is_visible(),
        )
    };
    let sky = match sky {
        Some(s) => s,
        None => return,
    };
    if !visible {
        return;
    }
    if !cfg_on {
        sky.set_veil([0.0, 0.0, 0.0, 0.0], 0.0);
        return;
    }
    let (rect, strength) = {
        let s = state.borrow();
        match active_tab(&s) {
            Some(t) => measure_tab(&t.panes, &sky.widget().clone().upcast::<gtk4::Widget>()),
            None => ([0.0, 0.0, 0.0, 0.0], 0.0),
        }
    };
    sky.set_veil(rect, strength);
}

fn vte_of(term: &Rc<Term>) -> Option<vte4::Terminal> {
    let w = term.widget();
    let obj: &gtk4::Widget = w.upcast_ref::<gtk4::Widget>();
    if let Some(t) = obj.downcast_ref::<vte4::Terminal>() {
        return Some(t.clone());
    }
    if let Some(ov) = obj.downcast_ref::<gtk4::Overlay>() {
        if let Some(c) = ov.child() {
            if let Some(t) = c.downcast_ref::<vte4::Terminal>() {
                return Some(t.clone());
            }
        }
    }
    None
}

fn visible_rows(vte: &vte4::Terminal) -> Option<(Vec<usize>, usize)> {
    let cols = vte.column_count();
    let rows = vte.row_count();
    if cols <= 0 || rows <= 0 {
        return None;
    }
    let mut out = Vec::with_capacity(rows as usize);
    let top = crate::term::top_row(vte).floor() as i64;
    for r in (0..rows).map(|r| r + top as std::ffi::c_long) {
        let (text, _) = vte.text_range_format(vte4::Format::Text, r, 0, r, cols);
        let len = match text {
            Some(g) => g.chars().count(),
            None => 0,
        };
        out.push(len);
    }
    Some((out, cols as usize))
}

fn text_box(
    vte: &vte4::Terminal,
    first: usize,
    last: usize,
    longest: usize,
    cols: usize,
) -> Option<(f32, f32, f32, f32)> {
    let w = vte.width().max(1) as f32;
    let h = vte.height().max(1) as f32;
    let rows = vte.row_count().max(1) as f32;
    let cols_f = cols.max(1) as f32;
    let cell_w = w / cols_f;
    let cell_h = h / rows;
    let x0 = 0.0f32;
    let y0 = first as f32 * cell_h;
    let x1 = (longest as f32 * cell_w).min(w);
    let y1 = ((last + 1) as f32 * cell_h).min(h);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1, y1))
}

/// `sky` is the widget that the rect belongs to: it lies under the whole window, also under the side panel.
fn measure_tab(panes: &Rc<PaneTree>, sky: &gtk4::Widget) -> ([f32; 4], f32) {
    let terms = panes.terms();
    let mut best_strength = 0.0f32;
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = 0.0f32;
    let mut max_y = 0.0f32;
    let mut any = false;
    for term in &terms {
        let w = term.widget();
        if !w.is_visible() {
            continue;
        }
        let vte = match vte_of(term) {
            Some(v) => v,
            None => continue,
        };
        let (rows, cols) = match visible_rows(&vte) {
            Some(v) => v,
            None => continue,
        };
        let (strength, first, last, longest) = fill_of(&rows, cols);
        let (x0, y0, x1, y1) = match text_box(&vte, first, last, longest, cols) {
            Some(b) => b,
            None => continue,
        };
        let s = strength as f32;
        if s > best_strength {
            best_strength = s;
        }
        if s > 0.0 {
            // Where this pane is on the sky. Without it the light lay on the first pane, whoever had the text.
            let Some(at) = vte.compute_bounds(sky) else { continue };
            let (dx, dy) = (at.x(), at.y());
            let (x0, y0, x1, y1) = (x0 + dx - 14.0, y0 + dy - 8.0, x1 + dx + 14.0, y1 + dy + 8.0);
            any = true;
            if x0 < min_x { min_x = x0; }
            if y0 < min_y { min_y = y0; }
            if x1 > max_x { max_x = x1; }
            if y1 > max_y { max_y = y1; }
        }
    }
    if !any {
        return ([0.0, 0.0, 0.0, 0.0], 0.0);
    }
    let (ww, wh) = (sky.width().max(1) as f32, sky.height().max(1) as f32);
    let rect = [
        (min_x / ww).clamp(0.0, 1.0),
        (1.0 - max_y / wh).clamp(0.0, 1.0),
        (max_x / ww).clamp(0.0, 1.0),
        (1.0 - min_y / wh).clamp(0.0, 1.0),
    ];
    (rect, best_strength)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_empty() {
        assert_eq!(fill_of(&[], 80), (0.0, 0, 0, 0));
    }

    #[test]
    fn fill_all_blank() {
        assert_eq!(fill_of(&[0, 0, 0], 80), (0.0, 0, 0, 0));
    }

    #[test]
    fn fill_zero_cols() {
        assert_eq!(fill_of(&[10, 20], 0), (0.0, 0, 0, 0));
    }

    #[test]
    fn fill_one_full_row() {
        let (s, first, last, longest) = fill_of(&[80], 80);
        assert!(s > 0.0);
        assert_eq!(first, 0);
        assert_eq!(last, 0);
        assert_eq!(longest, 80);
    }

    #[test]
    fn fill_sparse_is_zero() {
        let mut rows = vec![0usize; 60];
        rows[10] = 5;
        let (s, first, last, longest) = fill_of(&rows, 80);
        assert_eq!(first, 10);
        assert_eq!(last, 10);
        assert_eq!(longest, 5);
        assert!(s < 0.05, "s={}", s);
    }

    #[test]
    fn fill_dense_is_high() {
        let rows = vec![80usize; 60];
        let (s, first, last, longest) = fill_of(&rows, 80);
        assert!(s > 0.8, "s={}", s);
        assert_eq!(first, 0);
        assert_eq!(last, 59);
        assert_eq!(longest, 80);
    }

    #[test]
    fn fill_first_last_bounds() {
        let mut rows = vec![0usize; 20];
        rows[3] = 10;
        rows[7] = 40;
        rows[15] = 20;
        let (_, first, last, longest) = fill_of(&rows, 80);
        assert_eq!(first, 3);
        assert_eq!(last, 15);
        assert_eq!(longest, 40);
    }

    #[test]
    fn fill_monotonic_in_density() {
        let sparse = fill_of(&[10, 0, 0, 0, 0, 0, 0, 0, 0, 0], 80).0;
        let dense = fill_of(&[10, 10, 10, 10, 10, 10, 10, 10, 10, 10], 80).0;
        assert!(dense > sparse);
    }

    #[test]
    fn fill_monotonic_in_longest() {
        let short = fill_of(&[10, 10, 10, 10], 80).0;
        let long = fill_of(&[80, 80, 80, 80], 80).0;
        assert!(long > short);
    }

    #[test]
    fn fill_cap_at_085() {
        let rows = vec![80usize; 60];
        let (s, _, _, _) = fill_of(&rows, 80);
        assert!(s <= 0.85 + 1e-9);
    }

    #[test]
    fn a_few_lines_get_the_full_light() {
        let mut rows = vec![0usize; 40];
        assert!(fill_of(&rows, 100).0 == 0.0);
        for r in rows.iter_mut().take(5) {
            *r = 12;
        }
        assert!(fill_of(&rows, 100).0 > 0.7, "five short lines on a bright kolam must be easy to read");
        rows.truncate(1);
        assert!(fill_of(&[4, 0, 0, 0], 100).0 < 0.05, "a lone prompt keeps the whole sky");
    }

    #[test]
    fn next_wait_rules() {
        assert_eq!(next_wait(None), 80);
        assert_eq!(next_wait(Some(0)), 250);
        assert_eq!(next_wait(Some(100)), 150);
        assert_eq!(next_wait(Some(170)), 80);
        assert_eq!(next_wait(Some(249)), 80);
        assert_eq!(next_wait(Some(250)), 80);
        assert_eq!(next_wait(Some(1000)), 80);
    }

    #[test]
    fn watch_asks_once() {
        let mut w = Watch { last_ms: None, pending: false };
        assert_eq!(w.ask(0), Some(80));
        for _ in 0..1000 {
            assert_eq!(w.ask(0), None);
        }
        w.done(1000);
        assert_eq!(w.ask(1100), Some(150));
    }
}
