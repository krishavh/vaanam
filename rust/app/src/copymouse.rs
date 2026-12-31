use super::*;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use vte4::prelude::*;

pub(crate) fn wire(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let widget = term.widget().clone();
    let controller = gtk4::EventControllerLegacy::new();
    controller.set_propagation_phase(gtk4::PropagationPhase::Capture);

    let state_weak = Rc::downgrade(state);
    let term_weak = Rc::downgrade(term);
    let bidi_held = Rc::new(Cell::new(false));

    controller.connect_event(move |_, event| {
        crate::crash::guard("copy-mouse", || {
            let Some(state) = state_weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(term) = term_weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let widget = term.widget();

            if crate::textglue::copy_on(&state, &term) {
                match event.event_type() {
                    gdk::EventType::ButtonPress => {
                        if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                            if btn.button() == 1 {
                                if let Some((row, col)) = cell_from_event(widget, event) {
                                    crate::textglue::copy_click(&state, row, col);
                                }
                            }
                        }
                        glib::Propagation::Stop
                    }
                    gdk::EventType::ButtonRelease
                    | gdk::EventType::MotionNotify
                    | gdk::EventType::TouchBegin
                    | gdk::EventType::TouchUpdate
                    | gdk::EventType::TouchEnd
                    | gdk::EventType::TouchCancel => glib::Propagation::Stop,
                    gdk::EventType::Scroll => {
                        if let Some(scroll) = event.downcast_ref::<gdk::ScrollEvent>() {
                            let (_, dy) = scroll.deltas();
                            let ch = widget.char_height() as f64;
                            let rows = wheel_rows(scroll.direction(), dy, scroll.unit(), ch);
                            let top = crate::term::top_row(widget);
                            let (_, total) = crate::term::rows_total(widget);
                            let page = crate::term::page_rows(widget);
                            let max_top = (total - page).max(0.0);
                            let next = (top + rows).clamp(0.0, max_top);
                            crate::term::set_top_row(widget, next);
                        }
                        glib::Propagation::Stop
                    }
                    _ => glib::Propagation::Proceed,
                }
            } else {
                match event.event_type() {
                    gdk::EventType::ButtonPress => {
                        if let Some(btn) = event.downcast_ref::<gdk::ButtonEvent>() {
                            let mods = event.modifier_state();
                            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
                            if btn.button() == 1 && ctrl && !widget.enables_bidi() {
                                widget.set_enable_bidi(true);
                                bidi_held.set(true);
                            } else if !ctrl && bidi_held.get() {
                                schedule_bidi_off(widget.clone(), bidi_held.clone());
                            }
                        }
                    }
                    gdk::EventType::ButtonRelease | gdk::EventType::GrabBroken => {
                        if bidi_held.get() {
                            schedule_bidi_off(widget.clone(), bidi_held.clone());
                        }
                    }
                    _ => {}
                }
                glib::Propagation::Proceed
            }
        })
        .unwrap_or(glib::Propagation::Proceed)
    });

    widget.add_controller(controller);
}

fn schedule_bidi_off(widget: vte4::Terminal, held: Rc<Cell<bool>>) {
    if held.replace(false) {
        glib::idle_add_local_once(move || {
            widget.set_enable_bidi(false);
        });
    }
}

fn cell_from_event(widget: &vte4::Terminal, event: &gdk::Event) -> Option<(i64, usize)> {
    let (x, y) = event.position()?;
    let native = widget.native()?;
    let (sx, sy) = native.surface_transform();
    let p = native.compute_point(
        widget,
        &gtk4::graphene::Point::new((x - sx) as f32, (y - sy) as f32),
    )?;
    let cw = widget.char_width() as f64;
    let ch = widget.char_height() as f64;
    let top = crate::term::top_row(widget);
    let cols = widget.column_count() as usize;
    cell_at(p.x() as f64, p.y() as f64, cw, ch, top, cols)
}

fn cell_at(
    px: f64,
    py: f64,
    char_width: f64,
    char_height: f64,
    top_row: f64,
    cols: usize,
) -> Option<(i64, usize)> {
    if char_width <= 0.0
        || char_height <= 0.0
        || !px.is_finite()
        || !py.is_finite()
        || !top_row.is_finite()
        || px < 0.0
        || py < 0.0
    {
        return None;
    }
    let row_f = (top_row + py / char_height).floor();
    let col_f = (px / char_width).floor();
    if row_f < 0.0 || col_f < 0.0 {
        return None;
    }
    let col = col_f as usize;
    if col >= cols {
        return None;
    }
    Some((row_f as i64, col))
}

fn wheel_rows(
    direction: gdk::ScrollDirection,
    dy: f64,
    unit: gdk::ScrollUnit,
    char_height: f64,
) -> f64 {
    match direction {
        gdk::ScrollDirection::Up => -3.0,
        gdk::ScrollDirection::Down => 3.0,
        gdk::ScrollDirection::Smooth => {
            if unit == gdk::ScrollUnit::Wheel {
                dy * 3.0
            } else if char_height > 0.0 {
                dy / char_height
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_at_basic() {
        assert_eq!(cell_at(0.0, 0.0, 10.0, 20.0, 0.0, 80), Some((0, 0)));
        assert_eq!(cell_at(9.9, 19.9, 10.0, 20.0, 0.0, 80), Some((0, 0)));
        assert_eq!(cell_at(10.0, 20.0, 10.0, 20.0, 0.0, 80), Some((1, 1)));
        assert_eq!(cell_at(10.0, 20.0, 10.0, 20.0, 5.0, 80), Some((6, 1)));
        assert_eq!(cell_at(0.0, 12.0, 10.0, 20.0, 10.5, 80), Some((11, 0)));
    }

    #[test]
    fn cell_at_limits() {
        assert_eq!(cell_at(-0.1, 0.0, 10.0, 20.0, 0.0, 80), None);
        assert_eq!(cell_at(0.0, -0.1, 10.0, 20.0, 0.0, 80), None);
        assert_eq!(cell_at(0.0, 0.0, 0.0, 20.0, 0.0, 80), None);
        assert_eq!(cell_at(0.0, 0.0, 10.0, 0.0, 0.0, 80), None);
        assert_eq!(cell_at(800.0, 0.0, 10.0, 20.0, 0.0, 80), None);
        assert_eq!(cell_at(0.0, 0.0, 10.0, 20.0, -5.0, 80), None);
    }

    #[test]
    fn wheel_rows_values() {
        assert_eq!(
            wheel_rows(gdk::ScrollDirection::Up, 0.0, gdk::ScrollUnit::Wheel, 20.0),
            -3.0
        );
        assert_eq!(
            wheel_rows(gdk::ScrollDirection::Down, 0.0, gdk::ScrollUnit::Wheel, 20.0),
            3.0
        );
        assert_eq!(
            wheel_rows(gdk::ScrollDirection::Smooth, 2.0, gdk::ScrollUnit::Wheel, 20.0),
            6.0
        );
        assert_eq!(
            wheel_rows(gdk::ScrollDirection::Smooth, 40.0, gdk::ScrollUnit::Surface, 20.0),
            2.0
        );
        assert_eq!(
            wheel_rows(gdk::ScrollDirection::Smooth, 40.0, gdk::ScrollUnit::Surface, 0.0),
            0.0
        );
    }
}
