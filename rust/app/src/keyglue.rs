//! Key presses and releases of the terminal widget for programs that want exact keys.
//! The bytes come from `keycodes`, the switches from `proglue::Wire`.

use super::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use vte4::TerminalExt;

use crate::keycodes;
use crate::proglue::Wire;

/// Which flags can be promised here. Dead keys and input methods must work in every program.
/// On Wayland the desktop runs the input method and gives us only keys that it does not want: all five (31).
/// Elsewhere the module in the program needs the letters itself: 7 (no "all keys", no text).
pub fn promise(wayland: bool, im_module: Option<&str>) -> u32 {
    if wayland {
        match im_module {
            None | Some("") | Some("wayland") | Some("simple") | Some("gtk-im-context-simple") => 31,
            _ => 7,
        }
    } else {
        7
    }
}

/// The flags that this display can promise.
pub fn mask() -> u32 {
    let display = match gtk4::gdk::Display::default() {
        Some(d) => d,
        None => return 7,
    };
    let wayland = display.type_().name() == "GdkWaylandDisplay";
    let im = std::env::var("GTK_IM_MODULE").ok();
    promise(wayland, im.as_deref())
}

/// Keys that stay with the terminal widget: it scrolls or pastes with them.
pub fn widget_keeps(name: &str, shift: bool, ctrl: bool, alt: bool, second: bool) -> bool {
    let shift_only = shift && !ctrl && !alt;
    if shift_only && (name == "Insert" || name == "KP_Insert") {
        return true;
    }
    if second {
        return false;
    }
    if shift_only
        && matches!(
            name,
            "Page_Up"
                | "Page_Down"
                | "Home"
                | "End"
                | "KP_Page_Up"
                | "KP_Page_Down"
                | "KP_Home"
                | "KP_End"
        )
    {
        return true;
    }
    if ctrl && shift && !alt && matches!(name, "Up" | "Down" | "KP_Up" | "KP_Down") {
        return true;
    }
    false
}

struct Hands {
    down: RefCell<keycodes::Down>,
    im: gtk4::IMContextSimple,
    got: RefCell<Option<String>>,
    composing: Cell<bool>,
}

fn base_char(
    ctl: &gtk4::EventControllerKey,
    keycode: u32,
    keyval: gtk4::gdk::Key,
) -> Option<char> {
    let display = gtk4::gdk::Display::default()?;
    let map = display.map_keycode(keycode)?;
    let group = ctl
        .current_event()
        .and_then(|ev| ev.downcast::<gtk4::gdk::KeyEvent>().ok())
        .map(|ev| ev.layout())
        .unwrap_or(0);
    let mut first_level0: Option<gtk4::gdk::Key> = None;
    for (key, value) in map {
        if key.level() == 0 {
            if first_level0.is_none() {
                first_level0 = Some(value);
            }
            if key.group() == group as i32 {
                if let Some(c) = value.to_lower().to_unicode() {
                    return Some(c);
                }
            }
        }
    }
    if let Some(k) = first_level0 {
        if let Some(c) = k.to_lower().to_unicode() {
            return Some(c);
        }
    }
    keyval.to_lower().to_unicode()
}

fn mods_of(state: gtk4::gdk::ModifierType, ctl: &gtk4::EventControllerKey) -> keycodes::Mods {
    let (caps, num) = match ctl.current_event_device() {
        Some(dev) => (dev.is_caps_locked(), dev.is_num_locked()),
        None => (false, false),
    };
    keycodes::Mods {
        shift: state.contains(gtk4::gdk::ModifierType::SHIFT_MASK),
        alt: state.contains(gtk4::gdk::ModifierType::ALT_MASK),
        ctrl: state.contains(gtk4::gdk::ModifierType::CONTROL_MASK),
        cmd: state.contains(gtk4::gdk::ModifierType::SUPER_MASK)
            || state.contains(gtk4::gdk::ModifierType::META_MASK),
        caps,
        num,
    }
}

fn clean_text(c: char) -> Option<char> {
    if c.is_control() {
        None
    } else {
        Some(c)
    }
}

fn scroll_to_end(term: &vte4::Terminal) {
    if let Some(adj) = term.vadjustment() {
        let end = adj.upper() - adj.page_size();
        if (adj.value() - end).abs() > 0.5 {
            adj.set_value(end);
        }
    }
}

fn let_go(
    hands: &Rc<Hands>,
    wire: &Rc<Wire>,
    term: &vte4::Terminal,
) {
    let keys = hands.down.borrow_mut().take_all();
    hands.composing.set(false);
    hands.im.reset();
    let flags = wire.key_flags();
    if flags == 0 || !term.is_input_enabled() {
        return;
    }
    for key in keys {
        if let keycodes::Out::Bytes(b) =
            keycodes::encode(flags, key, keycodes::Mods::default(), keycodes::Kind::Release, None)
        {
            term.feed_child(&b);
        }
    }
}

pub fn attach(wire: &Rc<Wire>, term: &vte4::Terminal) {
    let im = gtk4::IMContextSimple::new();
    im.set_client_widget(Some(term));
    let hands = Rc::new(Hands {
        down: RefCell::new(keycodes::Down::new()),
        im,
        got: RefCell::new(None),
        composing: Cell::new(false),
    });

    {
        let weak_hands = Rc::downgrade(&hands);
        hands.im.connect_commit(move |_im, text| {
            crate::crash::guard("program keys", || {
                if let Some(h) = weak_hands.upgrade() {
                    let mut got = h.got.borrow_mut();
                    match got.as_mut() {
                        Some(s) => s.push_str(text),
                        None => *got = Some(text.to_string()),
                    }
                }
            });
        });
    }

    let ctl = gtk4::EventControllerKey::new();
    ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);

    {
        let weak_wire = Rc::downgrade(wire);
        let weak_term = term.downgrade();
        let hands = Rc::clone(&hands);
        ctl.connect_key_pressed(move |ctl, keyval, keycode, state| {
            crate::crash::guard("program keys", || {
                let wire = match weak_wire.upgrade() {
                    Some(w) => w,
                    None => return glib::Propagation::Proceed,
                };
                let term = match weak_term.upgrade() {
                    Some(t) => t,
                    None => return glib::Propagation::Proceed,
                };

                let flags = wire.key_flags();
                if flags == 0 || !term.is_input_enabled() {
                    hands.down.borrow_mut().release(keycode);
                    hands.composing.set(false);
                    return glib::Propagation::Proceed;
                }

                let name = keyval.name().map(|s| s.to_string()).unwrap_or_default();
                if widget_keeps(
                    &name,
                    state.contains(gtk4::gdk::ModifierType::SHIFT_MASK),
                    state.contains(gtk4::gdk::ModifierType::CONTROL_MASK),
                    state.contains(gtk4::gdk::ModifierType::ALT_MASK),
                    wire.second_screen(),
                ) {
                    return glib::Propagation::Proceed;
                }

                let mods = mods_of(state, ctl);
                let dead = name.starts_with("dead_") || name == "Multi_key";

                let key = match keycodes::named(&name) {
                    Some(k) => k,
                    None if dead => keycodes::Key::Other,
                    None => match base_char(ctl, keycode, keyval) {
                        Some(base) => {
                            let shifted = if mods.shift {
                                keyval.to_unicode()
                            } else {
                                None
                            };
                            let us = if crate::os::is_mac() {
                                None
                            } else {
                                keycodes::us_char(keycode)
                            };
                            keycodes::Key::Char { base, shifted, us }
                        }
                        None => keycodes::Key::Other,
                    },
                };

                let plain = !mods.ctrl && !mods.alt && !mods.cmd;
                let is_modifier = matches!(key, keycodes::Key::Modifier(_, _));
                let is_lock = matches!(key, keycodes::Key::Lock(_));

                if (flags & keycodes::ALL_KEYS) != 0
                    && plain
                    && !is_modifier
                    && !is_lock
                    && (hands.composing.get()
                        || dead
                        || matches!(key, keycodes::Key::Char { .. } | keycodes::Key::Other))
                {
                    *hands.got.borrow_mut() = None;
                    let ate = match ctl.current_event() {
                        Some(ev) => hands.im.filter_keypress(&ev),
                        None => false,
                    };
                    let text = hands.got.borrow_mut().take();
                    if ate {
                        match text {
                            None => {
                                hands.composing.set(true);
                                return glib::Propagation::Stop;
                            }
                            Some(text) => {
                                let was = hands.composing.replace(false);
                                let one = keyval.to_unicode();
                                if was || Some(text.as_str()) != one.map(|c| c.to_string()).as_deref() {
                                    let bytes = keycodes::text_only(flags, &text);
                                    if !bytes.is_empty() {
                                        term.feed_child(&bytes);
                                    }
                                    return glib::Propagation::Stop;
                                }
                            }
                        }
                    } else {
                        hands.composing.set(false);
                    }
                }

                if dead {
                    return glib::Propagation::Proceed;
                }

                let kind = hands.down.borrow_mut().press(keycode, key);
                let mods = keycodes::mods_after(key, mods, kind, false);
                let text = if plain {
                    keyval.to_unicode().and_then(clean_text)
                } else {
                    None
                };

                match keycodes::encode(flags, key, mods, kind, text) {
                    keycodes::Out::Widget => glib::Propagation::Proceed,
                    keycodes::Out::Nothing => glib::Propagation::Stop,
                    keycodes::Out::Bytes(b) => {
                        if !is_modifier && !is_lock && term.is_scroll_on_keystroke() {
                            scroll_to_end(&term);
                        }
                        term.feed_child(&b);
                        glib::Propagation::Stop
                    }
                }
            })
            .unwrap_or(glib::Propagation::Proceed)
        });
    }

    {
        let weak_wire = Rc::downgrade(wire);
        let weak_term = term.downgrade();
        let hands = Rc::clone(&hands);
        ctl.connect_key_released(move |ctl, _keyval, keycode, state| {
            crate::crash::guard("program keys", || {
                let wire = match weak_wire.upgrade() {
                    Some(w) => w,
                    None => return,
                };
                let term = match weak_term.upgrade() {
                    Some(t) => t,
                    None => return,
                };

                let key = match hands.down.borrow_mut().release(keycode) {
                    Some(k) => k,
                    None => return,
                };
                let flags = wire.key_flags();
                if flags == 0 || !term.is_input_enabled() {
                    return;
                }
                let other = hands.down.borrow().other_held(keycode, key);
                let mods = mods_of(state, ctl);
                let mods = keycodes::mods_after(key, mods, keycodes::Kind::Release, other);
                if let keycodes::Out::Bytes(b) =
                    keycodes::encode(flags, key, mods, keycodes::Kind::Release, None)
                {
                    term.feed_child(&b);
                }
            });
        });
    }

    term.add_controller(ctl);

    let focus = gtk4::EventControllerFocus::new();
    {
        let weak_wire = Rc::downgrade(wire);
        let weak_term = term.downgrade();
        let hands = Rc::clone(&hands);
        focus.connect_leave(move |_focus| {
            crate::crash::guard("program keys", || {
                let wire = match weak_wire.upgrade() {
                    Some(w) => w,
                    None => return,
                };
                let term = match weak_term.upgrade() {
                    Some(t) => t,
                    None => return,
                };
                let_go(&hands, &wire, &term);
            });
        });
    }
    term.add_controller(focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promise_rows() {
        assert_eq!(promise(true, None), 31);
        assert_eq!(promise(true, Some("")), 31);
        assert_eq!(promise(true, Some("wayland")), 31);
        assert_eq!(promise(true, Some("simple")), 31);
        assert_eq!(promise(true, Some("gtk-im-context-simple")), 31);
        assert_eq!(promise(true, Some("ibus")), 7);
        assert_eq!(promise(false, None), 7);
        assert_eq!(promise(false, Some("wayland")), 7);
    }

    #[test]
    fn widget_keeps_rows() {
        assert!(widget_keeps("Insert", true, false, false, true));
        assert!(widget_keeps("KP_Insert", true, false, false, true));
        assert!(!widget_keeps("Insert", false, false, false, true));
        assert!(widget_keeps("Page_Up", true, false, false, false));
        assert!(widget_keeps("KP_Home", true, false, false, false));
        assert!(!widget_keeps("Page_Up", true, false, false, true));
        assert!(widget_keeps("Up", true, true, false, false));
        assert!(widget_keeps("KP_Down", true, true, false, false));
        assert!(!widget_keeps("Up", true, true, true, false));
        assert!(!widget_keeps("Up", true, false, false, false));
        assert!(!widget_keeps("Home", true, true, false, false));
        assert!(!widget_keeps("a", true, false, false, false));
    }
}
