// Start the shell of the tab in front before the window is on the screen.

use super::*;
use vte4::prelude::TerminalExt;

/// Columns and rows of the text area: the window without what stands around the text.
pub(crate) fn grid(win: (i32, i32), around: (i32, i32), cell: (i64, i64)) -> Option<(i64, i64)> {
    if cell.0 <= 0 || cell.1 <= 0 {
        return None;
    }
    let w = win.0 as i64 - around.0 as i64;
    let h = win.1 as i64 - around.1 as i64;
    if w <= 0 || h <= 0 {
        return None;
    }
    let cols = w / cell.0;
    let rows = h / cell.1;
    if cols < 20 || rows < 5 {
        return None;
    }
    Some((cols, rows))
}

/// Sum of the margins of `from` and of every widget above it, up to and including `to`.
/// The margins of `skip` are left out: the page sets them to 0 in an idle callback of
/// `PaneTree::new`, before the first layout, so they must not count here.
fn margins_up(from: &gtk4::Widget, to: &gtk4::Widget, skip: &gtk4::Widget) -> Option<(i32, i32)> {
    let mut w = from.clone();
    let mut mw = 0i32;
    let mut mh = 0i32;
    loop {
        if w != *skip {
            mw += w.margin_start() + w.margin_end();
            mh += w.margin_top() + w.margin_bottom();
        }
        if w == *to {
            return Some((mw, mh));
        }
        match w.parent() {
            Some(p) => w = p,
            None => return None,
        }
    }
}

/// Start the shell of the tab in front now; the first layout of the window comes about 200 ms later.
pub(crate) fn start_shell(state: &Rc<RefCell<State>>) {
    let (panes, window, hud, content, top_handle) = {
        let s = state.borrow();
        let panes = match active_tab(&s) {
            Some(t) => t.panes.clone(),
            None => return,
        };
        let content = match s.top_handle.parent() {
            Some(p) => p,
            None => return,
        };
        (panes, s.window.clone(), s.hud.clone(), content, s.top_handle.clone())
    };
    if panes.len() != 1 {
        return;
    }
    if window.is_maximized() || window.is_fullscreen() || !window.is_decorated() || window.is_mapped() {
        return;
    }
    let term = panes.active();
    let vte = term.vte();
    let cell_w = vte.char_width();
    let cell_h = vte.char_height();
    if cell_w <= 0 || cell_h <= 0 {
        return;
    }
    let (win_w, win_h) = window.default_size();
    if win_w <= 0 || win_h <= 0 {
        return;
    }
    // The terminal is the largest child: give it the whole window first, so that the measure below
    // sees the text at its real size.
    vte.set_size(win_w as i64 / cell_w, win_h as i64 / cell_h);
    let cols_now = vte.column_count();
    let rows_now = vte.row_count();
    let pad_w = (vte.measure(Orientation::Horizontal, -1).1 - (cols_now * cell_w) as i32).max(0);
    let pad_h = (vte.measure(Orientation::Vertical, -1).1 - (rows_now * cell_h) as i32).max(0);
    let page = panes.widget();
    let (marg_w, marg_h) = match margins_up(
        vte.upcast_ref::<gtk4::Widget>(),
        &content,
        page.upcast_ref::<gtk4::Widget>(),
    ) {
        Some(v) => v,
        None => return,
    };
    let hud_w = if hud.is_shown() {
        hud.widget().measure(Orientation::Horizontal, -1).1
    } else {
        0
    };
    // `is_visible()` asks all parents too and the window is not shown yet: ask the widget itself.
    let top_h = if top_handle.property::<bool>("visible") {
        top_handle.measure(Orientation::Vertical, -1).1
    } else {
        0
    };
    let around_w = pad_w + marg_w + hud_w;
    let around_h = pad_h + marg_h + top_h;
    if startline::on() {
        startline::mark(&format!(
            "room around the text {}x{}, cell {}x{}",
            around_w, around_h, cell_w, cell_h
        ));
    }
    let (cols, rows) = match grid((win_w, win_h), (around_w, around_h), (cell_w, cell_h)) {
        Some(v) => v,
        None => return,
    };
    if !term.start_early(cols, rows) {
        return;
    }
    if startline::on() {
        let vte_c = vte.clone();
        crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
            startline::mark(&format!(
                "grid at the start {}x{}, now {}x{}",
                cols,
                rows,
                vte_c.column_count(),
                vte_c.row_count()
            ));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::grid;

    #[test]
    fn grid_worked_example() {
        assert_eq!(grid((1320, 820), (340, 70), (9, 18)), Some((108, 41)));
    }

    #[test]
    fn grid_refuses_bad_cells_and_small_areas() {
        assert_eq!(grid((1320, 820), (340, 70), (0, 18)), None);
        assert_eq!(grid((1320, 820), (340, 70), (9, -1)), None);
        assert_eq!(grid((1320, 820), (1320, 70), (9, 18)), None);
        assert_eq!(grid((1320, 820), (340, 820), (9, 18)), None);
        // 19 columns is under 20.
        assert_eq!(grid((340 + 19 * 9, 820), (340, 70), (9, 18)), None);
        // 4 rows is under 5.
        assert_eq!(grid((1320, 70 + 4 * 18), (340, 70), (9, 18)), None);
        assert_eq!(grid((340 + 20 * 9, 70 + 5 * 18), (340, 70), (9, 18)), Some((20, 5)));
    }
}
