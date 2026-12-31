//! Measure the time a tab change takes until the window paints.

use super::*;

use std::time::Instant;

use gtk4::glib;
use gtk4::prelude::*;

pub(crate) fn run(state: &Rc<RefCell<State>>, n: usize) {
    let window = state.borrow().window.clone();
    let frame_clock = match window.frame_clock() {
        Some(fc) => fc,
        None => {
            println!("TABTIME none");
            return;
        }
    };
    let tabs = state.borrow().tabs.len();
    if tabs < 2 {
        println!("TABTIME none");
        return;
    }
    let n = n.clamp(1, 200);
    let samples: Rc<RefCell<Vec<f64>>> = Rc::new(RefCell::new(Vec::with_capacity(n)));
    let started: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let remaining = Rc::new(Cell::new(n));
    let handler: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    let finished = Rc::new(Cell::new(false));

    let finish = {
        let samples = samples.clone();
        let handler = handler.clone();
        let fc = frame_clock.clone();
        let finished = finished.clone();
        move || {
            if finished.replace(true) {
                return;
            }
            if let Some(h) = handler.borrow_mut().take() {
                fc.disconnect(h);
            }
            println!("{}", summary(&samples.borrow()));
        }
    };

    let st = state.clone();
    let fc = frame_clock.clone();
    let samples_c = samples.clone();
    let started_c = started.clone();
    let remaining_c = remaining.clone();
    let finished_c = finished.clone();
    let finish_c = finish.clone();
    let id = fc.connect_after_paint(move |_| {
        crate::crash::guard("after_paint", || {
            if let Some(t0) = started_c.take() {
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                samples_c.borrow_mut().push(ms);
                if remaining_c.get() == 0 {
                    finish_c();
                }
            }
        });
    });
    *handler.borrow_mut() = Some(id);

    let st_c = st.clone();
    let started_c = started.clone();
    let remaining_c = remaining.clone();
    let samples_c = samples.clone();
    let finish_c = finish.clone();
    crate::timers::timeout_add_local(Duration::from_millis(200), move || {
        if finished_c.get() {
            return glib::ControlFlow::Break;
        }
        if let Some(t0) = started_c.take() {
            let ms = (t0.elapsed().as_secs_f64() * 1000.0).min(200.0);
            samples_c.borrow_mut().push(ms);
        }
        let left = remaining_c.get();
        if left == 0 {
            finish_c();
            return glib::ControlFlow::Break;
        }
        remaining_c.set(left - 1);
        started_c.set(Some(Instant::now()));
        action_next_tab(&st_c);
        glib::ControlFlow::Continue
    });
}

fn summary(ms: &[f64]) -> String {
    if ms.is_empty() {
        return "TABTIME none".to_string();
    }
    let mut v: Vec<f64> = ms.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    let median = if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    };
    let worst = v[n - 1];
    format!("TABTIME n={} median={:.1} worst={:.1}", n, median, worst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_empty() {
        assert_eq!(summary(&[]), "TABTIME none");
    }

    #[test]
    fn summary_odd() {
        assert_eq!(summary(&[5.0, 1.0, 3.0]), "TABTIME n=3 median=3.0 worst=5.0");
    }

    #[test]
    fn summary_even() {
        assert_eq!(summary(&[4.0, 1.0, 3.0, 2.0]), "TABTIME n=4 median=2.5 worst=4.0");
    }

    #[test]
    fn summary_single() {
        assert_eq!(summary(&[7.9]), "TABTIME n=1 median=7.9 worst=7.9");
    }
}
