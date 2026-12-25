//! Stop a timer that may be over already.
//!
//! `glib::SourceId::remove()` panics when the timer has fired or was removed before. A panic inside
//! a GTK callback ends the whole window with every shell in it. So the window never calls
//! `remove()` on a timer: it calls `stop()`, which does nothing when the timer is gone.

use gtk4::glib;
use std::time::Duration;

pub trait Stop {
    fn stop(self);
}

impl Stop for glib::SourceId {
    fn stop(self) {
        if let Some(source) = glib::MainContext::default().find_source_by_id(&self) {
            source.destroy();
        }
    }
}

impl Stop for gtk4::TickCallbackId {
    fn stop(self) {
        self.remove();
    }
}

// ---- timers with a net under them (see crash.rs). The names are those of glib.

/// After so many errors a repeating timer stops for good.
const MAX_ERRORS: u32 = 20;

fn repeat(mut f: impl FnMut() -> glib::ControlFlow + 'static) -> impl FnMut() -> glib::ControlFlow + 'static {
    let mut errors = 0;
    move || match crate::crash::guard("timer", &mut f) {
        Some(c) => c,
        None if errors < MAX_ERRORS => {
            errors += 1;
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    }
}

pub fn timeout_add_local(every: Duration, f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::timeout_add_local(every, repeat(f))
}

pub fn timeout_add_seconds_local(every: u32, f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::timeout_add_seconds_local(every, repeat(f))
}

pub fn timeout_add_local_once(after: Duration, f: impl FnOnce() + 'static) -> glib::SourceId {
    glib::timeout_add_local_once(after, move || {
        crate::crash::guard("timer", f);
    })
}

pub fn idle_add_local(f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::idle_add_local(repeat(f))
}

pub fn idle_add_local_once(f: impl FnOnce() + 'static) -> glib::SourceId {
    glib::idle_add_local_once(move || {
        crate::crash::guard("timer", f);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests run on many threads: only one at a time may own the default main context.
    #[test]
    fn a_timer_that_is_over_can_be_stopped() {
        let ctx = glib::MainContext::default();
        let Ok(_own) = ctx.acquire() else { return };
        let id = glib::timeout_add_local_once(Duration::from_millis(1), || {});
        std::thread::sleep(Duration::from_millis(10));
        while ctx.iteration(false) {}
        id.stop(); // remove() would panic here
        let id = glib::timeout_add_local_once(Duration::from_secs(60), || {});
        let raw = id.as_raw();
        id.stop();
        let gone = unsafe { glib::ffi::g_main_context_find_source_by_id(std::ptr::null_mut(), raw) };
        assert!(gone.is_null());
    }

    /// Nobody brings the dangerous call back.
    #[test]
    fn no_timer_is_removed_directly() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for e in std::fs::read_dir(src).unwrap().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("rs") || p.ends_with("timers.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            for (n, l) in text.lines().enumerate() {
                assert!(
                    !l.contains("id.remove()") && !l.contains("old.remove()"),
                    "{}:{}: use stop() of timers.rs",
                    p.display(),
                    n + 1
                );
            }
        }
    }
}
