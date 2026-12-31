//! Stop a timer that may be over already.
//!
//! `glib::SourceId::remove()` panics when the timer has fired or was removed before. A panic inside
//! a GTK callback ends the whole window with every shell in it. So the window never calls
//! `remove()` on a timer: it calls `stop()`, which does nothing when the timer is gone.

use gtk4::glib;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

// ---- what is alive (leak check). Counts objects by name on the main thread.

thread_local! {
    static ALIVE: RefCell<BTreeMap<&'static str, i64>> = const { RefCell::new(BTreeMap::new()) };
}

/// One counted object. Drop takes one off the count.
pub struct Alive {
    name: &'static str,
}

impl Drop for Alive {
    fn drop(&mut self) {
        let _ = ALIVE.try_with(|m| {
            if let Ok(mut m) = m.try_borrow_mut() {
                if let Some(v) = m.get_mut(self.name) {
                    *v -= 1;
                }
            }
        });
    }
}

/// Add one to the count of `name`.
pub fn one(name: &'static str) -> Alive {
    let _ = ALIVE.try_with(|m| {
        if let Ok(mut m) = m.try_borrow_mut() {
            *m.entry(name).or_insert(0) += 1;
        }
    });
    Alive { name }
}

/// How many objects of `name` are alive on this thread.
#[allow(dead_code)] // part of the alive API; tests use it
pub fn count(name: &str) -> i64 {
    ALIVE
        .try_with(|m| {
            m.try_borrow()
                .ok()
                .and_then(|m| m.get(name).copied())
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

/// "LIVE term=2 timer=14 wire=2": names in alphabetical order, all names that were ever used, also with 0.
pub fn line() -> String {
    let body = ALIVE
        .try_with(|m| match m.try_borrow() {
            Ok(m) => {
                let parts: Vec<String> =
                    m.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
                parts.join(" ")
            }
            Err(_) => String::new(),
        })
        .unwrap_or_default();
    format!("LIVE {}", body)
}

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

fn repeat(
    name: &'static str,
    mut f: impl FnMut() -> glib::ControlFlow + 'static,
) -> impl FnMut() -> glib::ControlFlow + 'static {
    let alive = one(name);
    let mut errors = 0;
    move || {
        let _alive = &alive;
        match crate::crash::guard("timer", &mut f) {
            Some(c) => c,
            None if errors < MAX_ERRORS => {
                errors += 1;
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        }
    }
}

pub fn timeout_add_local(every: Duration, f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::timeout_add_local(every, repeat("timer", f))
}

pub fn timeout_add_seconds_local(every: u32, f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::timeout_add_seconds_local(every, repeat("timer", f))
}

pub fn timeout_add_local_once(after: Duration, f: impl FnOnce() + 'static) -> glib::SourceId {
    let alive = one("timer");
    glib::timeout_add_local_once(after, move || {
        let _alive = alive;
        crate::crash::guard("timer", f);
    })
}

pub fn idle_add_local(f: impl FnMut() -> glib::ControlFlow + 'static) -> glib::SourceId {
    glib::idle_add_local(repeat("idle", f))
}

pub fn idle_add_local_once(f: impl FnOnce() + 'static) -> glib::SourceId {
    let alive = one("idle");
    glib::idle_add_local_once(move || {
        let _alive = alive;
        crate::crash::guard("timer", f);
    })
}

/// Work in slices: `f` runs again 1 ms after its last run ENDED, until it says Break. A repeating timer whose work takes longer than its pace is
/// always ready, and then the window does not paint; here everything else gets its turn between two slices. A picture takes longer than 1 ms, so
/// the timer would be ready again after each picture and idle work (answers to `vaanam ctl`, events of programs) would get no turn for seconds:
/// after the 1 ms the slice waits for an idle turn.
pub fn slices(f: impl FnMut() -> glib::ControlFlow + 'static) {
    slices_boxed(Box::new(f));
}

fn slices_boxed(mut f: Box<dyn FnMut() -> glib::ControlFlow>) {
    timeout_add_local_once(Duration::from_millis(1), move || {
        idle_add_local_once(move || {
            let flow = crate::crash::guard("timer", &mut *f).unwrap_or(glib::ControlFlow::Break);
            if flow == glib::ControlFlow::Continue {
                slices_boxed(f);
            }
        });
    });
}

extern "C" {
    fn g_unix_fd_add(
        fd: libc::c_int,
        condition: glib::ffi::GIOCondition,
        f: unsafe extern "C" fn(libc::c_int, glib::ffi::GIOCondition, *mut libc::c_void) -> libc::c_int,
        data: *mut libc::c_void,
    ) -> libc::c_uint;
}

unsafe extern "C" fn on_fd_readable(
    _fd: libc::c_int,
    _cond: glib::ffi::GIOCondition,
    data: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: data is the Box<Box<dyn FnMut() -> ControlFlow>> that on_readable made.
    let f = unsafe { &mut *(data as *mut Box<dyn FnMut() -> glib::ControlFlow>) };
    let flow = crate::crash::guard("timer", || f()).unwrap_or(glib::ControlFlow::Continue);
    match flow {
        glib::ControlFlow::Continue => 1,
        glib::ControlFlow::Break => {
            // SAFETY: the box is ours; the source is removed when we return 0.
            drop(unsafe { Box::from_raw(data as *mut Box<dyn FnMut() -> glib::ControlFlow>) });
            0
        }
    }
}

/// Call `f` when the file descriptor can be read. Ends when `f` returns Break. The descriptor must stay open.
pub fn on_readable(fd: std::os::fd::RawFd, mut f: impl FnMut() -> glib::ControlFlow + 'static) {
    let alive = one("watch");
    let wrapped = move || {
        let _alive = &alive;
        f()
    };
    let data = Box::into_raw(Box::new(Box::new(wrapped) as Box<dyn FnMut() -> glib::ControlFlow>));
    // SAFETY: the C callback gets the box back and frees it on Break; the fd stays open as long as
    // the caller keeps it.
    unsafe {
        g_unix_fd_add(fd, glib::ffi::G_IO_IN, on_fd_readable, data.cast());
    }
}

/// How much of the window a person sees.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rest {
    Front,
    Back,
    Hidden,
}

/// Milliseconds between two calls in each state. 0 = it does not run in that state.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub front: u64,
    pub back: u64,
    pub hidden: u64,
}

impl Pace {
    pub fn at(&self, r: Rest) -> u64 {
        match r {
            Rest::Front => self.front,
            Rest::Back => self.back,
            Rest::Hidden => self.hidden,
        }
    }
}

struct Paced {
    pace: Pace,
    id: Cell<Option<glib::SourceId>>,
    f: RefCell<Box<dyn FnMut() -> glib::ControlFlow>>,
    over: Cell<bool>,
}

thread_local! {
    static REST: Cell<Rest> = const { Cell::new(Rest::Front) };
    static PACED: RefCell<Vec<Rc<Paced>>> = const { RefCell::new(Vec::new()) };
}

fn arm(p: &Rc<Paced>) {
    if let Some(old) = p.id.take() {
        old.stop();
    }
    let ms = p.pace.at(rest());
    if ms == 0 {
        return;
    }
    let weak = Rc::downgrade(p);
    let id = timeout_add_local(Duration::from_millis(ms), move || {
        let Some(p) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let flow = match p.f.try_borrow_mut() {
            Ok(mut f) => crate::crash::guard("timer", &mut *f).unwrap_or(glib::ControlFlow::Continue),
            Err(_) => glib::ControlFlow::Continue,
        };
        match flow {
            glib::ControlFlow::Continue => glib::ControlFlow::Continue,
            glib::ControlFlow::Break => {
                p.id.set(None);
                p.over.set(true);
                PACED.with(|list| {
                    list.borrow_mut().retain(|x| !Rc::ptr_eq(x, &p));
                });
                glib::ControlFlow::Break
            }
        }
    });
    p.id.set(Some(id));
}

/// A repeating timer whose pace follows the state of the window. It ends when `f` returns Break.
pub fn paced(pace: Pace, f: impl FnMut() -> glib::ControlFlow + 'static) {
    let p = Rc::new(Paced {
        pace,
        id: Cell::new(None),
        f: RefCell::new(Box::new(f)),
        over: Cell::new(false),
    });
    PACED.with(|list| list.borrow_mut().push(p.clone()));
    arm(&p);
}

pub fn set_rest(r: Rest) {
    let before = rest();
    if before == r {
        return;
    }
    REST.with(|c| c.set(r));
    let list: Vec<Rc<Paced>> = PACED.with(|l| l.borrow().clone());
    for p in list {
        if p.over.get() {
            continue;
        }
        let ms = p.pace.at(r);
        let old = p.pace.at(before);
        if ms == old {
            continue;
        }
        arm(&p);
        let flow = match p.f.try_borrow_mut() {
            Ok(mut f) => crate::crash::guard("timer", &mut *f).unwrap_or(glib::ControlFlow::Continue),
            Err(_) => glib::ControlFlow::Continue,
        };
        if flow == glib::ControlFlow::Break {
            if let Some(id) = p.id.take() {
                id.stop();
            }
            p.over.set(true);
            PACED.with(|l| {
                l.borrow_mut().retain(|x| !Rc::ptr_eq(x, &p));
            });
        }
    }
}

pub fn rest() -> Rest {
    REST.with(|c| c.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests run on many threads: only one at a time may own the default main context.
    fn own(ctx: &glib::MainContext) -> Option<glib::MainContextAcquireGuard<'_>> {
        let start = std::time::Instant::now();
        loop {
            if let Ok(guard) = ctx.acquire() {
                return Some(guard);
            }
            if start.elapsed() >= Duration::from_secs(5) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_timer_that_is_over_can_be_stopped() {
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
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

    #[test]
    fn alive_counts_up_and_down() {
        let a = one("t_alive_a");
        let b = one("t_alive_b");
        assert_eq!(count("t_alive_a"), 1);
        assert_eq!(count("t_alive_b"), 1);
        drop(a);
        assert_eq!(count("t_alive_a"), 0);
        assert_eq!(count("t_alive_b"), 1);
        drop(b);
        let l = line();
        assert!(l.starts_with("LIVE "));
        let ia = l.find("t_alive_a=0").unwrap();
        let ib = l.find("t_alive_b=0").unwrap();
        assert!(ia < ib, "names in alphabetical order");
    }

    #[test]
    fn alive_in_closure() {
        let alive = one("t_alive_c");
        let c = move || {
            let _a = &alive;
        };
        assert_eq!(count("t_alive_c"), 1);
        drop(c);
        assert_eq!(count("t_alive_c"), 0);
    }

    #[test]
    fn pace_at_cases() {
        let p = Pace { front: 50, back: 100, hidden: 0 };
        assert_eq!(p.at(Rest::Front), 50);
        assert_eq!(p.at(Rest::Back), 100);
        assert_eq!(p.at(Rest::Hidden), 0);
    }

    #[test]
    fn a_paced_timer_follows_the_rest() {
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
        let hits = Rc::new(Cell::new(0u32));
        let hits_c = hits.clone();
        let stop = Rc::new(Cell::new(false));
        let stop_c = stop.clone();
        let mut n = 0u32;
        paced(Pace { front: 1, back: 0, hidden: 0 }, move || {
            hits_c.set(hits_c.get() + 1);
            n += 1;
            if stop_c.get() || n >= 1000 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(hits.get() > 0, "front runs");
        let before = hits.get();
        set_rest(Rest::Hidden);
        assert_eq!(hits.get(), before + 1, "one call on going to rest");
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(20) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hits.get(), before + 1, "then still");
        set_rest(Rest::Front);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(hits.get() > before + 1, "front runs again");
        set_rest(Rest::Front);
        stop.set(true);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            ctx.iteration(false);
            let empty = PACED.with(|l| l.borrow().is_empty());
            if empty {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn slices_let_the_idle_run() {
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
        let idle_done = Rc::new(Cell::new(0u32));
        let idle_at_fifth = Rc::new(Cell::new(0u32));
        let idle_c = idle_done.clone();
        let idle_at_fifth_c = idle_at_fifth.clone();
        let mut n = 0u32;
        slices(move || {
            std::thread::sleep(Duration::from_millis(5));
            n += 1;
            if n == 5 {
                idle_at_fifth_c.set(idle_c.get());
            }
            if n >= 5 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        let idle_id = glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            idle_done.set(idle_done.get() + 1);
            glib::ControlFlow::Continue
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(2) && idle_at_fifth.get() == 0 {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            idle_at_fifth.get() > 0,
            "the idle source ran before the fifth slice"
        );
        idle_id.stop();
    }

    #[test]
    fn slices_let_a_timer_and_the_idle_run() {
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
        let timer_done = Rc::new(Cell::new(0u32));
        let idle_done = Rc::new(Cell::new(0u32));
        let timer_at_fifth = Rc::new(Cell::new(0u32));
        let idle_at_fifth = Rc::new(Cell::new(0u32));
        let timer_c = timer_done.clone();
        let idle_c = idle_done.clone();
        let timer_at_c = timer_at_fifth.clone();
        let idle_at_c = idle_at_fifth.clone();
        let mut n = 0u32;
        slices(move || {
            std::thread::sleep(Duration::from_millis(5));
            n += 1;
            if n == 5 {
                timer_at_c.set(timer_c.get());
                idle_at_c.set(idle_c.get());
            }
            if n >= 5 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        let timer_id = timeout_add_local(Duration::from_millis(8), move || {
            timer_done.set(timer_done.get() + 1);
            glib::ControlFlow::Continue
        });
        let idle_id = glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            idle_done.set(idle_done.get() + 1);
            glib::ControlFlow::Continue
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(2)
            && (timer_at_fifth.get() == 0 || idle_at_fifth.get() == 0)
        {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            timer_at_fifth.get() > 0,
            "the 8 ms timer ran before the fifth slice"
        );
        assert!(
            idle_at_fifth.get() > 0,
            "the idle source ran before the fifth slice"
        );
        timer_id.stop();
        idle_id.stop();
    }

    #[test]
    fn a_readable_fd_calls_once_per_byte() {
        use std::io::{Read, Write};
        use std::os::fd::AsRawFd;
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
        let (mut a, b) = std::os::unix::net::UnixStream::pair().unwrap();
        let hits = Rc::new(Cell::new(0u32));
        let hits_c = hits.clone();
        let mut b = b;
        on_readable(b.as_raw_fd(), move || {
            hits_c.set(hits_c.get() + 1);
            let mut buf = [0u8; 1];
            let _ = b.read(&mut buf);
            glib::ControlFlow::Break
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(10) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hits.get(), 0, "nothing written, no call");
        a.write_all(b"x").unwrap();
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(50) && hits.get() == 0 {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hits.get(), 1, "one byte, one call");
        // The closure owns the other end and was dropped at Break: the write may fail.
        let _ = a.write_all(b"y");
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hits.get(), 1, "the source ended on Break");
    }

    #[test]
    fn a_paced_timer_runs_again_after_hidden() {
        let ctx = glib::MainContext::default();
        let Some(_own) = own(&ctx) else { return };
        let hits = Rc::new(Cell::new(0u32));
        let hits_c = hits.clone();
        let stop = Rc::new(Cell::new(false));
        let stop_c = stop.clone();
        let mut n = 0u32;
        paced(Pace { front: 1, back: 1, hidden: 0 }, move || {
            hits_c.set(hits_c.get() + 1);
            n += 1;
            if stop_c.get() || n >= 1000 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(20) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(hits.get() > 0, "front runs");
        let before = hits.get();
        set_rest(Rest::Hidden);
        assert_eq!(hits.get(), before + 1, "one call on going to rest");
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(20) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hits.get(), before + 1, "then still");
        set_rest(Rest::Front);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(hits.get() > before + 1, "front runs again");
        set_rest(Rest::Front);
        stop.set(true);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            ctx.iteration(false);
            let empty = PACED.with(|l| l.borrow().is_empty());
            if empty {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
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
