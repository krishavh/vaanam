//! What programs may tell the window: the window side.
//! One `Wire` per pane carries the relay, the kitty keyboard modes and the
//! progress of the program. The relay thread only queues events; the GTK main
//! thread turns them into clipboard writes, notes and progress.
//! The output of the program leaves the relay through a `FeedEnd` and is fed
//! to VTE on the main thread.
//! Pure logic in `progscan`, `prognote` and `progkeys`; this file wires it in.

use super::*;

use std::collections::{HashMap, VecDeque};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use vte4::TerminalExt;

use crate::carry::Carry;
use crate::config::Config;
use crate::progkeys;
use crate::prognote;
use crate::progscan::{Event, Take};
use crate::relay::Relay;

/// What the window hears from a program, after the wire has parsed it.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Clip(prognote::Clip),
    Note(prognote::Note),
    TooLong(&'static str),
}

thread_local! {
    static WIRES: std::cell::RefCell<HashMap<u64, Weak<Wire>>> =
        std::cell::RefCell::new(HashMap::new());
    static NOTE_RATE: std::cell::RefCell<prognote::Rate> =
        std::cell::RefCell::new(prognote::Rate::new());
    static LAST_NOTE: std::cell::RefCell<String> = std::cell::RefCell::new(String::new());
    static CLIP_NOTICE_AT: std::cell::Cell<i64> = const { std::cell::Cell::new(i64::MIN / 2) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static RELAY_ENV: OnceLock<Option<bool>> = OnceLock::new();

const MARK_EVERY: usize = 256 * 1024;

fn relay_env() -> Option<bool> {
    *RELAY_ENV.get_or_init(|| {
        match std::env::var("VAANAM_RELAY") {
            Ok(v) if v == "1" => Some(true),
            Ok(v) if v == "0" => Some(false),
            _ => None,
        }
    })
}

fn take_of(cfg: &Config, props: bool) -> Take {
    Take {
        clipboard: cfg.program_clipboard,
        notes: cfg.program_notes,
        keys: cfg.program_keys,
        pictures: cfg.program_pictures && props,
        sync: true,
    }
}

/// True for a progress note: OSC 9 with a payload that starts with `4;`.
fn is_progress(ev: &Event) -> bool {
    match ev {
        Event::Note(9, payload) => payload.starts_with(b"4;"),
        _ => false,
    }
}

fn is_picture_ctl(ev: &Event) -> bool {
    matches!(ev, Event::Erase(_) | Event::Screen(_) | Event::Reset)
}

/// Queue rule: at most 64 events; a new clipboard event replaces a waiting one
/// at the same place, and a new progress note replaces a waiting one; a full
/// queue drops the new event. Erase, Screen and Reset go to the back, are
/// dropped when the same event is already last, and have a limit of 256.
fn push(q: &mut VecDeque<Event>, ev: Event) {
    if matches!(ev, Event::Clipboard(_)) {
        if let Some(pos) = q.iter().position(|e| matches!(e, Event::Clipboard(_))) {
            q[pos] = ev;
            return;
        }
    }
    if is_progress(&ev) {
        if let Some(pos) = q.iter().position(is_progress) {
            q[pos] = ev;
            return;
        }
    }
    if is_picture_ctl(&ev) {
        if q.back() == Some(&ev) {
            return;
        }
        if q.len() >= 256 {
            return;
        }
        q.push_back(ev);
        return;
    }
    if q.len() >= 64 {
        return;
    }
    q.push_back(ev);
}

fn pump_id(id: u64) {
    let wire = WIRES.with(|m| m.borrow().get(&id).and_then(Weak::upgrade));
    if let Some(wire) = wire {
        wire.pump();
    }
}

fn drain_queue(id: u64, queue: &Arc<Mutex<VecDeque<Event>>>, wake: &Arc<AtomicBool>) {
    wake.store(false, Ordering::Release);
    let events: Vec<Event> = {
        let mut q = queue.lock().unwrap_or_else(|p| p.into_inner());
        std::mem::take(&mut *q).into_iter().collect()
    };
    let wire = WIRES.with(|m| m.borrow().get(&id).and_then(Weak::upgrade));
    if let Some(wire) = wire {
        wire.dispatch(events);
    }
}

fn enqueue_event(
    id: u64,
    queue: &Arc<Mutex<VecDeque<Event>>>,
    wake: &Arc<AtomicBool>,
    ev: Event,
) {
    {
        let mut q = queue.lock().unwrap_or_else(|p| p.into_inner());
        push(&mut q, ev);
    }
    if !wake.swap(true, Ordering::AcqRel) {
        let wake2 = Arc::clone(wake);
        let q2 = Arc::clone(queue);
        glib::idle_add_once(move || {
            crate::crash::guard("program queue", || {
                drain_queue(id, &q2, &wake2);
            });
        });
    }
}

fn copied_text(n: usize) -> String {
    if n == 1 {
        "A PROGRAM COPIED 1 CHARACTER".to_string()
    } else {
        format!("A PROGRAM COPIED {} CHARACTERS", n)
    }
}

pub struct Wire {
    id: u64,
    take: std::cell::Cell<Take>,
    relay_on: std::cell::Cell<bool>,
    relay: std::cell::RefCell<Option<Relay>>,
    callbacks: std::cell::RefCell<Vec<Rc<dyn Fn(&Heard)>>>,
    notes: std::cell::RefCell<prognote::Notes>,
    progress: std::cell::Cell<Option<f32>>,
    clip_count: std::cell::Cell<u64>,
    note_count: std::cell::Cell<u64>,
    read_count: std::cell::Cell<u64>,
    refused_count: std::cell::Cell<u64>,
    modes: Arc<Mutex<progkeys::Modes>>,
    real: std::cell::RefCell<Option<OwnedFd>>,
    layer: std::cell::RefCell<Option<Rc<crate::piclayer::Layer>>>,
    pending: Arc<Mutex<Option<crate::picdec::Order>>>,
    pictures_on: Arc<AtomicBool>,
    first: std::cell::RefCell<Vec<u8>>,
    queue: std::cell::RefCell<Option<(Arc<Mutex<VecDeque<Event>>>, Arc<AtomicBool>)>>,
    carry: std::cell::RefCell<Carry>,
    frozen: std::cell::RefCell<Option<Box<dyn FnOnce(bool)>>>,
    feed: std::cell::RefCell<Option<crate::feedpipe::FeedEnd>>,
    feed_term: std::cell::RefCell<glib::WeakRef<vte4::Terminal>>,
    outstanding: std::cell::Cell<usize>,
    blocked: std::cell::Cell<bool>,
    since_mark: std::cell::Cell<usize>,
    mark_count: std::cell::Cell<u64>,
    tail: std::cell::RefCell<Vec<u8>>,
    feed_wired: std::cell::Cell<bool>,
    rows: std::cell::RefCell<crate::rowgate::RowGate>,
    _alive: crate::timers::Alive,
    pace: std::cell::RefCell<crate::feedpace::Pace>,
    screen_cb: std::cell::RefCell<Option<Rc<dyn Fn()>>>,
}

impl Wire {
    pub fn new(cfg: &Config) -> Rc<Wire> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let w = Rc::new(Wire {
            id,
            take: std::cell::Cell::new(take_of(cfg, crate::vteprops::available())),
            relay_on: std::cell::Cell::new(cfg.relay),
            relay: std::cell::RefCell::new(None),
            callbacks: std::cell::RefCell::new(Vec::new()),
            notes: std::cell::RefCell::new(prognote::Notes::new()),
            progress: std::cell::Cell::new(None),
            clip_count: std::cell::Cell::new(0),
            note_count: std::cell::Cell::new(0),
            read_count: std::cell::Cell::new(0),
            refused_count: std::cell::Cell::new(0),
            modes: Arc::new(Mutex::new(progkeys::Modes::new())),
            real: std::cell::RefCell::new(None),
            layer: std::cell::RefCell::new(None),
            pending: Arc::new(Mutex::new(None)),
            pictures_on: Arc::new(AtomicBool::new(cfg.program_pictures)),
            first: std::cell::RefCell::new(Vec::new()),
            queue: std::cell::RefCell::new(None),
            carry: std::cell::RefCell::new(Carry::default()),
            frozen: std::cell::RefCell::new(None),
            feed: std::cell::RefCell::new(None),
            feed_term: std::cell::RefCell::new(glib::WeakRef::new()),
            outstanding: std::cell::Cell::new(0),
            blocked: std::cell::Cell::new(false),
            since_mark: std::cell::Cell::new(0),
            mark_count: std::cell::Cell::new(0),
            tail: std::cell::RefCell::new(Vec::new()),
            feed_wired: std::cell::Cell::new(false),
            rows: std::cell::RefCell::new(crate::rowgate::RowGate::new()),
            _alive: crate::timers::one("wire"),
            pace: std::cell::RefCell::new(crate::feedpace::Pace::new()),
            screen_cb: std::cell::RefCell::new(None),
        });
        WIRES.with(|m| {
            m.borrow_mut().insert(id, Rc::downgrade(&w));
        });
        w
    }

    pub fn set_config(&self, cfg: &Config) {
        let take = take_of(cfg, crate::vteprops::available());
        self.take.set(take);
        self.relay_on.set(cfg.relay);
        self.pictures_on.store(cfg.program_pictures, Ordering::Relaxed);
        if let Some(relay) = self.relay.borrow().as_ref() {
            relay.set_take(take);
        }
        if !cfg.program_pictures {
            let layer = self.layer.borrow().clone();
            if let Some(layer) = layer {
                layer.clear();
            }
        }
        if !cfg.program_keys {
            let mut m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
            m.reset();
        }
    }

    pub fn set_layer(&self, layer: Rc<crate::piclayer::Layer>) {
        *self.layer.borrow_mut() = Some(layer);
    }

    pub fn set_carry(&self, c: Carry) {
        *self.carry.borrow_mut() = c;
    }

    /// Feed the bytes that a moved shell still had, after its last `set_pty`.
    pub fn feed_carry(&self, term: &vte4::Terminal) {
        let carry = self.carry.take();
        if !carry.output.is_empty() {
            term.feed(&carry.output);
        }
        if !carry.input.is_empty() {
            term.feed_child(&carry.input);
        }
    }

    /// Ask the relay to stop at a clean place. `done(true)` when the marker came,
    /// `done(false)` when a freeze is already waiting or no relay runs.
    pub fn freeze(&self, done: Box<dyn FnOnce(bool)>) {
        if self.relay.borrow().is_none() || !crate::vteprops::available() {
            done(true);
            return;
        }
        if self.frozen.borrow().is_some() {
            done(false);
            return;
        }
        *self.frozen.borrow_mut() = Some(done);
        if let Some(relay) = self.relay.borrow().as_ref() {
            relay.freeze();
        }
    }

    /// Drop a waiting freeze without calling it, and let the relay go on.
    pub fn thaw(&self) {
        self.frozen.borrow_mut().take();
        if let Some(relay) = self.relay.borrow().as_ref() {
            relay.thaw();
        }
    }

    /// Take the relay out and return what it still holds, with the key modes.
    pub fn leave(&self) -> Option<Carry> {
        let relay = self.relay.borrow_mut().take()?;
        let left = relay.leave();
        let rest = {
            let feed = self.feed.borrow();
            match feed.as_ref() {
                Some(end) => end.take(usize::MAX),
                None => Vec::new(),
            }
        };
        *self.feed.borrow_mut() = None;
        let keys = {
            let m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
            m.to_text()
        };
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = None;
        *self.real.borrow_mut() = None;
        let tail = {
            let mut t = self.tail.borrow_mut();
            std::mem::take(&mut *t)
        };
        self.rows.borrow_mut().reset();
        let mut output = tail;
        output.extend_from_slice(&rest);
        output.extend_from_slice(&left.output);
        Some(Carry {
            output,
            input: left.input,
            keys,
        })
    }

    pub fn layer(&self) -> Option<Rc<crate::piclayer::Layer>> {
        self.layer.borrow().clone()
    }

    pub fn wanted(&self) -> bool {
        match relay_env() {
            Some(v) => v,
            None => self.relay_on.get(),
        }
    }

    pub fn keep_first(&self, bytes: &[u8]) -> bool {
        if !self.wanted() || self.relay.borrow().is_some() {
            return false;
        }
        self.first.borrow_mut().extend_from_slice(bytes);
        true
    }

    pub fn feed_first(&self, term: &vte4::Terminal) {
        let bytes = {
            let mut f = self.first.borrow_mut();
            std::mem::take(&mut *f)
        };
        if !bytes.is_empty() {
            term.feed(&bytes);
        }
    }

    pub fn engage(self: &Rc<Self>, term: &vte4::Terminal, real: BorrowedFd<'_>) -> bool {
        let ok = self.engage_inner(term, real);
        self.feed_first(term);
        ok
    }

    fn engage_inner(self: &Rc<Self>, term: &vte4::Terminal, real: BorrowedFd<'_>) -> bool {
        if self.relay.borrow().is_some() {
            return false;
        }
        if !self.wanted() {
            return false;
        }

        let real_fd = match real.try_clone_to_owned() {
            Ok(fd) => fd,
            Err(e) => {
                eprintln!("vaanam-rs: relay: clone pty: {}", e);
                return false;
            }
        };

        let front_fd = match real.try_clone_to_owned() {
            Ok(fd) => fd,
            Err(e) => {
                eprintln!("vaanam-rs: relay: clone pty: {}", e);
                return false;
            }
        };

        let carry = {
            let c = self.carry.borrow();
            c.clone()
        };
        {
            let mut m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
            *m = progkeys::Modes::from_text(&carry.keys);
            m.allow(crate::keyglue::mask());
        }

        let id = self.id;
        let modes = Arc::clone(&self.modes);
        let queue = Arc::new(Mutex::new(VecDeque::<Event>::new()));
        let wake = Arc::new(AtomicBool::new(false));
        *self.queue.borrow_mut() = Some((Arc::clone(&queue), Arc::clone(&wake)));
        let pending = Arc::clone(&self.pending);
        let pictures_on = Arc::clone(&self.pictures_on);
        let (known, active) = match self.layer.borrow().clone() {
            Some(layer) => (layer.known(), layer.active()),
            None => (
                Arc::new(Mutex::new(Vec::new())),
                Arc::new(AtomicBool::new(false)),
            ),
        };
        let mut kitty = crate::picdec::Kitty::with_known(known);

        let on_event: crate::relay::OnEvent = Box::new(move |ev: Event| {
            match ev {
                Event::KeysAsk => {
                    let m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    return crate::relay::Reply { send: m.answer(), wait: false };
                }
                Event::KeysPush(n) => {
                    let owner = crate::progfront::front(front_fd.as_fd()).group;
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.push(n, owner);
                    return crate::relay::Reply::default();
                }
                Event::KeysPop(n) => {
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.pop(n);
                    return crate::relay::Reply::default();
                }
                Event::KeysSet(a, b) => {
                    let owner = crate::progfront::front(front_fd.as_fd()).group;
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.set(a, b, owner);
                    return crate::relay::Reply::default();
                }
                Event::AskCell => {
                    let send = crate::progfront::size(front_fd.as_fd())
                        .map(crate::progfront::cell_answer)
                        .unwrap_or_default();
                    return crate::relay::Reply { send, wait: false };
                }
                Event::News(on) => {
                    let owner = crate::progfront::front(front_fd.as_fd()).group;
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.set_news(on, owner);
                    drop(m);
                    let send = if on {
                        crate::progfront::size(front_fd.as_fd())
                            .map(crate::progfront::news)
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    return crate::relay::Reply { send, wait: false };
                }
                Event::AskNews => {
                    let m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    let send = m.news_answer();
                    return crate::relay::Reply { send, wait: false };
                }
                Event::Sized => {
                    let front = crate::progfront::front(front_fd.as_fd());
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.sweep(front, &crate::progfront::alive);
                    let on = m.news();
                    drop(m);
                    let send = if on {
                        crate::progfront::size(front_fd.as_fd())
                            .map(crate::progfront::news)
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    return crate::relay::Reply { send, wait: false };
                }
                Event::Screen(b) => {
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.screen(b);
                    drop(m);
                    enqueue_event(id, &queue, &wake, Event::Screen(b));
                    return crate::relay::Reply::default();
                }
                Event::Reset => {
                    let mut m = modes.lock().unwrap_or_else(|p| p.into_inner());
                    m.reset();
                    drop(m);
                    if pictures_on.load(Ordering::Relaxed) {
                        enqueue_event(id, &queue, &wake, Event::Reset);
                    }
                    return crate::relay::Reply::default();
                }
                Event::Erase(n) => {
                    if pictures_on.load(Ordering::Relaxed) {
                        enqueue_event(id, &queue, &wake, Event::Erase(n));
                    }
                    return crate::relay::Reply::default();
                }
                Event::EraseHome => {
                    if pictures_on.load(Ordering::Relaxed) && active.load(Ordering::Relaxed) {
                        *pending.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some(crate::picdec::Order::EraseBelow);
                        return crate::relay::Reply { send: Vec::new(), wait: true };
                    }
                    return crate::relay::Reply::default();
                }
                Event::Kitty(p) => {
                    let (order, answer) = kitty.take(&p);
                    let send = answer.unwrap_or_default();
                    if let Some(o) = order {
                        *pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(o);
                        return crate::relay::Reply { send, wait: true };
                    }
                    return crate::relay::Reply { send, wait: false };
                }
                Event::Sixel(t) => {
                    if let Some(picture) = crate::picdec::sixel(&t) {
                        let order = crate::picdec::Order::Show {
                            id: 0,
                            picture,
                            want: crate::picdec::Want::default(),
                            after: crate::picdec::After::LastRowStart,
                            keep: false,
                            look: crate::picdec::Look::default(),
                        };
                        *pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(order);
                        return crate::relay::Reply { send: Vec::new(), wait: true };
                    }
                    return crate::relay::Reply::default();
                }
                Event::File(p) => {
                    if let Some(order) = crate::picdec::iterm(&p) {
                        *pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(order);
                        return crate::relay::Reply { send: Vec::new(), wait: true };
                    }
                    return crate::relay::Reply::default();
                }
                other => {
                    enqueue_event(id, &queue, &wake, other);
                    crate::relay::Reply::default()
                }
            }
        });

        let notify: Box<dyn Fn() + Send + Sync> = Box::new(move || {
            glib::idle_add_full(glib::Priority::HIGH_IDLE, move || {
                crate::crash::guard("program output", || pump_id(id));
                glib::ControlFlow::Break
            });
        });

        let (relay, master, end) =
            match Relay::start(real, self.take.get(), carry.output.clone(), notify, on_event) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("vaanam-rs: relay: {}", e);
                    return false;
                }
            };

        let pty = match vte4::Pty::foreign_sync(master, gtk4::gio::Cancellable::NONE) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("vaanam-rs: relay: foreign pty: {}", e);
                drop(relay);
                drop(end);
                crate::relay::packet_mode(real, true);
                return false;
            }
        };

        if !self.feed_wired.get() {
            self.feed_wired.set(true);
            let weak = Rc::downgrade(self);
            term.connect_contents_changed(move |_| {
                crate::crash::guard("program output", || {
                    if let Some(w) = weak.upgrade() {
                        w.fed();
                    }
                });
            });
        }

        term.set_pty(Some(&pty));
        if !carry.input.is_empty() {
            term.feed_child(&carry.input);
        }
        *self.carry.borrow_mut() = Carry::default();
        *self.relay.borrow_mut() = Some(relay);
        *self.real.borrow_mut() = Some(real_fd);
        *self.feed_term.borrow_mut() = term.downgrade();
        self.outstanding.set(0);
        self.blocked.set(false);
        *self.feed.borrow_mut() = Some(end);
        self.tail.borrow_mut().clear();
        self.since_mark.set(0);
        self.size_changed();
        self.pump_soon();
        if !crate::vteprops::available() {
            let weak = Rc::downgrade(self);
            crate::timers::timeout_add_local(std::time::Duration::from_millis(250), move || {
                let Some(w) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                if w.relay.borrow().is_none() {
                    return glib::ControlFlow::Break;
                }
                if w.outstanding.get() > 0 {
                    let term = w.feed_term.borrow().upgrade();
                    if let Some(term) = term {
                        if term.is_mapped() {
                            w.outstanding.set(0);
                            if w.blocked.get() {
                                w.blocked.set(false);
                                w.pump_soon();
                            }
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        true
    }

    /// VTE proved that it worked through the bytes it was given: the queue may
    /// take more. Called from `contents-changed` and from the `fed` termprop.
    pub fn fed(self: &Rc<Self>) {
        if self.outstanding.get() > 0 {
            self.outstanding.set(0);
            let now_ms = glib::monotonic_time() as f64 / 1000.0;
            let full = self.blocked.get();
            self.pace.borrow_mut().round(now_ms, full);
            if self.blocked.get() {
                self.blocked.set(false);
                self.pump_soon();
            }
        }
    }

    fn pump_soon(&self) {
        let id = self.id;
        glib::idle_add_full(glib::Priority::HIGH_IDLE, move || {
            crate::crash::guard("program output", || pump_id(id));
            glib::ControlFlow::Break
        });
    }

    /// Send bytes to VTE through the row gate. `mark` allows the fed-marker block.
    /// Returns true when the gate waits: do not pump again until the marker or the timer.
    fn feed_gated(self: &Rc<Self>, mut v: Vec<u8>, mark: bool, blocked: bool) -> bool {
        let mut held = false;
        if crate::vteprops::available() {
            let piece = self.rows.borrow_mut().take(v, std::time::Instant::now());
            v = piece.feed;
            if !piece.rest.is_empty() {
                *self.tail.borrow_mut() = piece.rest;
                held = true;
            }
        }
        if mark {
            self.since_mark.set(self.since_mark.get() + v.len());
            if !held && self.since_mark.get() >= MARK_EVERY && crate::vteprops::available() {
                let from = v.len().saturating_sub(65536);
                let c = from + crate::seqcut::cut(&v[from..]);
                let tail_bytes = v.split_off(c);
                *self.tail.borrow_mut() = tail_bytes;
                let n = self.mark_count.get() + 1;
                self.mark_count.set(n);
                let mut marker = Vec::new();
                marker.extend_from_slice(b"\x1b]666;");
                marker.extend_from_slice(shellint::PROP_FED.as_bytes());
                marker.push(b'=');
                marker.extend_from_slice(n.to_string().as_bytes());
                marker.extend_from_slice(b"\x1b\\");
                v.extend_from_slice(&marker);
                self.since_mark.set(0);
            }
        }
        let waiting = self.rows.borrow().waiting().is_some();
        if !v.is_empty() {
            self.outstanding.set(self.outstanding.get() + v.len());
            self.blocked.set(blocked);
            let term = self.feed_term.borrow().upgrade();
            if let Some(term) = term {
                term.feed(&v);
            }
        }
        if waiting {
            self.start_row_timer();
        }
        waiting
    }

    /// The gate waits: try again after ROW_LIMIT + 5 ms.
    fn start_row_timer(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::timers::timeout_add_local_once(
            crate::rowgate::ROW_LIMIT + std::time::Duration::from_millis(5),
            move || {
                let Some(w) = weak.upgrade() else {
                    return;
                };
                let go = w.rows.borrow_mut().late(std::time::Instant::now());
                if go {
                    w.pump();
                }
            },
        );
    }

    /// VTE reported the row marker `n`: go on when the gate waited for it.
    pub fn row_seen(self: &Rc<Self>, n: u64) {
        let go = self.rows.borrow_mut().seen(n);
        if go {
            self.fed();
            self.pump_soon();
        }
    }

    fn pump(self: &Rc<Self>) {
        if self.rows.borrow().waiting().is_some() {
            return;
        }
        // A tail that waits and no bytes in the queue: feed it alone, then pump again.
        if !self.tail.borrow().is_empty() {
            let has_bytes = {
                let feed = self.feed.borrow();
                match feed.as_ref() {
                    Some(end) => end.has_bytes(),
                    None => false,
                }
            };
            if !has_bytes {
                let tail = {
                    let mut t = self.tail.borrow_mut();
                    std::mem::take(&mut *t)
                };
                if !tail.is_empty() {
                    let waiting = self.feed_gated(tail, false, false);
                    if waiting {
                        return;
                    }
                    self.pump_soon();
                    return;
                }
            }
        }
        let chunk = self.pace.borrow().chunk();
        if self.outstanding.get() >= chunk {
            self.blocked.set(true);
            return;
        }
        let max = chunk.saturating_sub(self.outstanding.get()).max(1);
        let v_end = {
            let feed = self.feed.borrow();
            match feed.as_ref() {
                Some(end) => end.take(max),
                None => return,
            }
        };
        let full = v_end.len() == max;
        let mut v = {
            let mut t = self.tail.borrow_mut();
            std::mem::take(&mut *t)
        };
        if v.is_empty() {
            v = v_end;
        } else {
            v.extend_from_slice(&v_end);
        }
        if v.is_empty() {
            self.pace.borrow_mut().rest();
            return;
        }
        let waiting = self.feed_gated(v, true, full);
        if waiting {
            return;
        }
        if !self.blocked.get() {
            let more = {
                let feed = self.feed.borrow();
                match feed.as_ref() {
                    Some(end) => end.more(),
                    None => false,
                }
            };
            let tail_left = !self.tail.borrow().is_empty();
            if more || tail_left {
                self.pump_soon();
            }
        }
    }

    /// Another handle of the real pty of the shell while the relay runs.
    pub fn real(&self) -> Option<OwnedFd> {
        self.real.borrow().as_ref().and_then(|fd| fd.try_clone().ok())
    }

    pub fn size_changed(&self) {
        let term = self.feed_term.borrow().upgrade();
        let Some(term) = term else {
            return;
        };
        let w = term.char_width().max(0) as u32;
        let h = term.char_height().max(0) as u32;
        if let Some(relay) = self.relay.borrow().as_ref() {
            relay.set_cell(w, h);
        }
    }

    /// The window saw the marker termprop of wait `number`: work off the queue, place the
    /// waiting picture, then let the relay go on. Called on the main thread.
    pub fn placed(&self, number: u64) {
        let queue = self.queue.borrow().clone();
        if let Some((q, wake)) = queue {
            drain_queue(self.id, &q, &wake);
        }
        if number >= crate::gate::FREEZE {
            let done = self.frozen.borrow_mut().take();
            if let Some(done) = done {
                crate::timers::idle_add_local_once(move || {
                    done(true);
                });
            }
            return;
        }
        let order = {
            let mut p = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            p.take()
        };
        let layer = self.layer.borrow().clone();
        let bytes = match (layer, order) {
            (Some(layer), Some(order)) => layer.order(order),
            _ => Vec::new(),
        };
        if let Some(relay) = self.relay.borrow().as_ref() {
            relay.go(number, bytes);
        }
    }

    pub fn stop(&self) {
        self.relay.borrow_mut().take();
        *self.feed.borrow_mut() = None;
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = None;
        *self.real.borrow_mut() = None;
        self.tail.borrow_mut().clear();
        self.rows.borrow_mut().reset();
        self.since_mark.set(0);
        self.outstanding.set(0);
        self.blocked.set(false);
        self.pace.borrow_mut().rest();
    }

    pub fn connect<F: Fn(&Heard) + 'static>(&self, f: F) {
        self.callbacks.borrow_mut().push(Rc::new(f));
    }

    pub fn progress(&self) -> Option<f32> {
        self.progress.get()
    }

    pub fn clear_progress(&self) {
        self.progress.set(None);
    }

    /// A full-screen program is open: the terminal shows its second screen.
    pub fn second_screen(&self) -> bool {
        if self.relay.borrow().is_none() {
            return false;
        }
        let m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
        m.is_second()
    }

    /// A program that died without cleaning up must not leave the shell with unusable keys.
    pub fn key_flags(&self) -> u32 {
        if self.relay.borrow().is_none() {
            return 0;
        }
        let mut m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
        if m.flags() == 0 {
            return 0;
        }
        let front = {
            let real = self.real.borrow();
            match real.as_ref() {
                Some(fd) => Some(crate::progfront::front(fd.as_fd())),
                None => None,
            }
        };
        if let Some(front) = front {
            m.sweep(front, &crate::progfront::alive);
        }
        m.flags()
    }

    /// A prompt of a shell on another computer: fish there uses the flags 1 and 4 itself, the others are left over from a program.
    pub fn keys_calm(&self) {
        let flags = self.key_flags();
        let mut m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
        if flags & (2 | 8 | 16) != 0 || m.news() {
            m.reset();
        }
    }

    /// True when the terminal behind `term` is in raw mode (ICANON off).
    pub fn raw(&self, term: &vte4::Terminal) -> bool {
        use std::os::fd::AsRawFd;
        let real = self.real.borrow();
        if let Some(fd) = real.as_ref() {
            return crate::os::raw_mode(fd.as_raw_fd());
        }
        drop(real);
        match term.pty() {
            Some(pty) => crate::os::raw_mode(pty.fd().as_raw_fd()),
            None => false,
        }
    }

    pub fn has_relay(&self) -> bool {
        self.relay.borrow().is_some()
    }

    pub fn connect_screen<F: Fn() + 'static>(&self, f: F) {
        *self.screen_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn state_line(&self) -> String {
        let relay = if self.relay.borrow().is_some() { "on" } else { "off" };
        let keys = self.key_flags();
        let news = {
            let m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
            m.news()
        };
        let size = if news { "on" } else { "off" };
        let prog = match self.progress.get() {
            Some(v) => format!("{:.2}", v),
            None => "-".to_string(),
        };
        let chunk_kb = self.pace.borrow().chunk() / 1024;
        format!(
            "PROG relay={} clip={} note={} read={} refused={} keys={} size={} progress={} chunk={}kB",
            relay,
            self.clip_count.get(),
            self.note_count.get(),
            self.read_count.get(),
            self.refused_count.get(),
            keys,
            size,
            prog,
            chunk_kb
        )
    }

    fn dispatch(&self, events: Vec<Event>) {
        for ev in events {
            match ev {
                Event::Clipboard(payload) => {
                    let clip = prognote::clip(&payload);
                    match clip {
                        prognote::Clip::Read => {
                            self.read_count.set(self.read_count.get() + 1);
                        }
                        prognote::Clip::Write { .. } => {
                            self.clip_count.set(self.clip_count.get() + 1);
                            self.emit(Heard::Clip(clip));
                        }
                        prognote::Clip::Refused(_) => {
                            self.refused_count.set(self.refused_count.get() + 1);
                            self.emit(Heard::Clip(clip));
                        }
                    }
                }
                Event::Note(n, payload) => {
                    let said = {
                        let mut notes = self.notes.borrow_mut();
                        notes.take(n, &payload)
                    };
                    match said {
                        prognote::Said::Progress(p) => {
                            let v = match p {
                                prognote::Progress::Off => None,
                                prognote::Progress::Value(x) => Some(x),
                                prognote::Progress::Error(x) => Some(x),
                                prognote::Progress::Busy => None,
                                prognote::Progress::Paused(x) => Some(x),
                            };
                            self.progress.set(v);
                        }
                        prognote::Said::Note(note) => {
                            self.note_count.set(self.note_count.get() + 1);
                            self.emit(Heard::Note(note));
                        }
                        prognote::Said::Nothing => {}
                    }
                }
                Event::TooLong(kind) => {
                    self.refused_count.set(self.refused_count.get() + 1);
                    self.emit(Heard::TooLong(kind));
                }
                Event::Erase(n) => {
                    let layer = self.layer.borrow().clone();
                    if let Some(layer) = layer {
                        layer.erase(n);
                    }
                }
                Event::Screen(b) => {
                    if self.pictures_on.load(Ordering::Relaxed) {
                        let layer = self.layer.borrow().clone();
                        if let Some(layer) = layer {
                            layer.screen(b);
                        }
                    }
                    let cb = self.screen_cb.borrow().clone();
                    if let Some(cb) = cb {
                        cb();
                    }
                }
                Event::Reset => {
                    let layer = self.layer.borrow().clone();
                    if let Some(layer) = layer {
                        layer.clear();
                    }
                }
                Event::Kitty(_) | Event::Sixel(_) | Event::File(_) => {}
                Event::KeysAsk
                | Event::KeysPush(_)
                | Event::KeysPop(_)
                | Event::KeysSet(_, _)
                | Event::Sync(_)
                | Event::AskSync
                | Event::AskCell
                | Event::News(_)
                | Event::AskNews
                | Event::Sized
                | Event::EraseHome => {}
            }
        }
    }

    fn emit(&self, heard: Heard) {
        let cbs = self.callbacks.borrow().clone();
        for cb in cbs {
            cb(&heard);
        }
    }

    /// Sends keys in the new way while the program wants it. Call it FIRST in
    /// `Term::new`, before the other key controllers are added.
    pub fn attach_keys(self: &Rc<Self>, term: &vte4::Terminal) {
        crate::keyglue::attach(self, term);
    }

    /// A new prompt of a shell that does not use the protocol itself.
    pub fn keys_reset(&self) {
        let mut m = self.modes.lock().unwrap_or_else(|p| p.into_inner());
        m.reset();
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        WIRES.with(|m| {
            m.borrow_mut().remove(&self.id);
        });
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

pub(crate) fn wire(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    let wire = term.wire();
    let st = Rc::clone(state);
    wire.connect(move |heard| {
        crate::crash::guard("program event", || {
            match heard {
                Heard::Clip(prognote::Clip::Write { board, text }) => {
                    let display = gtk4::gdk::Display::default();
                    if let Some(d) = display {
                        match board {
                            prognote::Board::Clipboard => {
                                d.clipboard().set_text(text);
                                let now = glib::monotonic_time() / 1000;
                                let last = CLIP_NOTICE_AT.with(|c| c.get());
                                if now.saturating_sub(last) >= 1500 {
                                    CLIP_NOTICE_AT.with(|c| c.set(now));
                                    let n = text.chars().count();
                                    toast(&st, &copied_text(n), 2500);
                                }
                            }
                            prognote::Board::Primary => {
                                d.primary_clipboard().set_text(text);
                            }
                        }
                    }
                }
                Heard::Clip(prognote::Clip::Refused("size"))
                | Heard::TooLong("clipboard") => {
                    let now = glib::monotonic_time() / 1000;
                    let last = CLIP_NOTICE_AT.with(|c| c.get());
                    if now.saturating_sub(last) >= 1500 {
                        CLIP_NOTICE_AT.with(|c| c.set(now));
                        toast(&st, "A PROGRAM WANTED TO COPY TOO MUCH TEXT", 3000);
                    }
                }
                Heard::Clip(_) => {}
                Heard::Note(note) => {
                    let text = if note.title.is_empty() {
                        note.body.clone()
                    } else if note.body.is_empty() {
                        note.title.clone()
                    } else {
                        format!("{}: {}", note.title, note.body)
                    };
                    let now = glib::monotonic_time() / 1000;
                    let allowed = NOTE_RATE.with(|r| r.borrow_mut().allow(now, &text));
                    if !allowed {
                        return;
                    }
                    LAST_NOTE.with(|l| *l.borrow_mut() = text.clone());
                    let active = st.borrow().window.is_active();
                    let locked = st.borrow().input_locked.get();
                    if active || locked {
                        toast(&st, &text, 5000);
                    } else {
                        let title = if note.title.is_empty() {
                            "Vaanam".to_string()
                        } else {
                            note.title.clone()
                        };
                        crate::flow::desktop_note(&st, &title, &note.body);
                    }
                }
                Heard::TooLong(_) => {}
            }
        });
    });
}

pub(crate) fn debug_line(state: &Rc<RefCell<State>>) -> String {
    let line = match crate::active_term(state) {
        Some(term) => term.wire().state_line(),
        None => "PROG relay=off clip=0 note=0 read=0 refused=0 keys=0 size=off progress=-".to_string(),
    };
    let last = LAST_NOTE.with(|l| l.borrow().clone());
    format!("{} last=\"{}\"", line, last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev_clip(s: &str) -> Event {
        Event::Clipboard(s.as_bytes().to_vec())
    }

    #[test]
    fn queue_rule() {
        let mut q = VecDeque::new();
        for i in 0..64 {
            push(&mut q, Event::Note(9, vec![i as u8]));
        }
        assert_eq!(q.len(), 64);
        push(&mut q, Event::Note(9, vec![99]));
        assert_eq!(q.len(), 64);
        assert_eq!(q.back(), Some(&Event::Note(9, vec![63])));

        let mut q = VecDeque::new();
        push(&mut q, Event::Note(9, vec![1]));
        push(&mut q, ev_clip("a"));
        push(&mut q, Event::Note(9, vec![2]));
        push(&mut q, ev_clip("b"));
        assert_eq!(q.len(), 3);
        assert_eq!(q[0], Event::Note(9, vec![1]));
        assert_eq!(q[1], ev_clip("b"));
        assert_eq!(q[2], Event::Note(9, vec![2]));

        let mut q = VecDeque::new();
        for i in 0..64 {
            push(&mut q, Event::Note(9, vec![i as u8]));
        }
        push(&mut q, ev_clip("x"));
        assert_eq!(q.len(), 64);
        assert_eq!(q.back(), Some(&Event::Note(9, vec![63])));
    }

    #[test]
    fn queue_rule_progress() {
        let mut q = VecDeque::new();
        push(&mut q, Event::Note(9, b"4;1;10".to_vec()));
        push(&mut q, Event::Note(9, b"hello".to_vec()));
        push(&mut q, Event::Note(9, b"4;1;20".to_vec()));
        assert_eq!(q.len(), 2);
        assert_eq!(q[0], Event::Note(9, b"4;1;20".to_vec()));
        assert_eq!(q[1], Event::Note(9, b"hello".to_vec()));

        let mut q = VecDeque::new();
        for i in 0..64 {
            push(&mut q, Event::Note(9, vec![i as u8]));
        }
        push(&mut q, Event::Note(9, b"4;1;50".to_vec()));
        assert_eq!(q.len(), 64);
        assert_eq!(q.back(), Some(&Event::Note(9, vec![63])));
    }

    #[test]
    fn real_none_without_relay() {
        let w = Wire::new(&Config::default());
        assert!(w.real().is_none());
        w.stop();
        assert!(w.real().is_none());
    }

    #[test]
    fn copied_text_plural() {
        assert_eq!(copied_text(1), "A PROGRAM COPIED 1 CHARACTER");
        assert_eq!(copied_text(2), "A PROGRAM COPIED 2 CHARACTERS");
        assert_eq!(copied_text(0), "A PROGRAM COPIED 0 CHARACTERS");
    }

    #[test]
    fn take_from_config() {
        let mut cfg = Config::default();
        cfg.program_clipboard = true;
        cfg.program_notes = false;
        cfg.program_keys = true;
        cfg.program_pictures = false;
        let t = take_of(&cfg, true);
        assert!(t.clipboard);
        assert!(!t.notes);
        assert!(t.keys);
        assert!(!t.pictures);
        cfg.program_pictures = true;
        let t = take_of(&cfg, true);
        assert!(t.pictures);
        let t = take_of(&cfg, false);
        assert!(!t.pictures);
    }

    #[test]
    fn keep_first_when_relay_off() {
        let mut cfg = Config::default();
        cfg.relay = false;
        let w = Wire::new(&cfg);
        if w.wanted() {
            assert!(w.keep_first(b"ab"));
            assert!(w.keep_first(b"cd"));
            assert_eq!(*w.first.borrow(), b"abcd".to_vec());
        } else {
            assert!(!w.keep_first(b"ab"));
            assert!(w.first.borrow().is_empty());
        }
    }

    #[test]
    fn keep_first_when_relay_on() {
        let mut cfg = Config::default();
        cfg.relay = true;
        let w = Wire::new(&cfg);
        if w.wanted() {
            assert!(w.keep_first(b"one"));
            assert!(w.keep_first(b"two"));
            assert_eq!(*w.first.borrow(), b"onetwo".to_vec());
        } else {
            assert!(!w.keep_first(b"one"));
            assert!(w.first.borrow().is_empty());
        }
    }
}
