use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gtk4::accessible::{Property, Relation, State};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{AccessibleRole, AccessibleTristate};

thread_local! {
    static WAYS: RefCell<Vec<(glib::WeakRef<gtk4::Widget>, String)>> = RefCell::new(Vec::new());
    static SAID: RefCell<VecDeque<String>> = RefCell::new(VecDeque::new());
    static LAST_SAY: RefCell<Option<(String, Instant)>> = RefCell::new(None);
}

type AnnounceFn = unsafe extern "C" fn(*mut c_void, *const c_char, c_int);

static ANNOUNCE: OnceLock<Option<AnnounceFn>> = OnceLock::new();

fn announce_fn() -> Option<AnnounceFn> {
    *ANNOUNCE.get_or_init(|| {
        let lib = libloading::os::unix::Library::this();
        let sym = unsafe {
            lib.get::<AnnounceFn>(b"gtk_accessible_announce\0")
        };
        match sym {
            Ok(f) => Some(*f),
            Err(_) => None,
        }
    })
}

/// What can be done with a spoken line. It depends on the accessibility backend that GTK runs with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Voice {
    /// The backend speaks it: `gtk_accessible_announce`.
    Announce,
    /// A screen reader may listen, but this backend is not known to announce: change the name.
    Rename,
    /// Nobody listens.
    Nobody,
}

/// `gtk_accessible_announce` calls the backend's `announce` without asking if it has one, and GtkATContext gives no
/// default. The Homebrew GTK 4 has no real backend and runs with GtkTestATContext, which has none: a call to
/// address 0. So the symbol alone proves nothing; only a backend that is known to announce is called.
fn voice(backend: Option<&str>) -> Voice {
    match backend {
        Some("GtkAtSpiContext") => Voice::Announce,
        None | Some("GtkTestATContext") => Voice::Nobody,
        Some(_) => Voice::Rename,
    }
}

/// The type name of the accessibility backend of a widget. `AccessibleExt::at_context` promises that there is one, but
/// GTK gives NULL with GTK_A11Y=none, so ask GTK itself.
fn backend(w: &gtk4::Widget) -> Option<&'static str> {
    use gtk4::glib::translate::{from_glib_full, ToGlibPtr};
    let accessible: &gtk4::Accessible = w.upcast_ref();
    let context: Option<gtk4::ATContext> =
        unsafe { from_glib_full(gtk4::ffi::gtk_accessible_get_at_context(accessible.to_glib_none().0)) };
    context.map(|c| c.type_().name())
}

#[allow(dead_code)] // wired in later jobs
pub fn name(w: &impl IsA<gtk4::Accessible>, text: &str) {
    w.reset_relation(gtk4::AccessibleRelation::LabelledBy);
    w.update_property(&[Property::Label(text)]);
}

#[allow(dead_code)] // wired in later jobs
pub fn note(w: &impl IsA<gtk4::Accessible>, text: &str) {
    w.reset_relation(gtk4::AccessibleRelation::DescribedBy);
    w.update_property(&[Property::Description(text)]);
}

/// Name a DropDown and the inner toggle button that keeps the keyboard focus.
pub fn drop_name(d: &gtk4::DropDown, label: &str) {
    name(d, label);
    let renew = {
        let label = label.to_string();
        move |dd: &gtk4::DropDown| {
            let chosen = dd
                .selected_item()
                .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
                .map(|s| s.string().to_string())
                .unwrap_or_default();
            if let Some(child) = dd.first_child() {
                name(&child, &label);
                note(&child, &chosen);
            }
        }
    };
    renew(d);
    let renew = Rc::new(renew);
    d.connect_selected_notify(move |dd| {
        crate::crash::guard("drop name", || {
            renew(dd);
        });
    });
}

#[allow(dead_code)] // wired in later jobs
pub fn role(w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>), role: AccessibleRole) {
    if w.accessible_role() == role {
        return;
    }
    w.set_accessible_role(role);
}

#[allow(dead_code)] // wired in later jobs
pub fn part(w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>), r: AccessibleRole, text: &str) {
    role(w, r);
    name(w, text);
}

#[allow(dead_code)] // wired in later jobs
pub fn silent(w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>)) {
    role(w, AccessibleRole::Presentation);
}

#[allow(dead_code)] // wired in later jobs
pub fn picture(w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>), text: &str) {
    role(w, AccessibleRole::Img);
    name(w, text);
}

#[allow(dead_code)] // wired in later jobs
pub fn chosen(w: &impl IsA<gtk4::Accessible>, on: bool) {
    w.update_state(&[State::Selected(Some(on))]);
}

#[allow(dead_code)] // wired in later jobs
pub fn pressed(w: &impl IsA<gtk4::Accessible>, on: bool) {
    let tri = if on {
        AccessibleTristate::True
    } else {
        AccessibleTristate::False
    };
    w.update_state(&[State::Pressed(tri)]);
}

#[allow(dead_code)] // wired in later jobs
pub fn place(w: &impl IsA<gtk4::Accessible>, pos: usize, of: usize) {
    let p = i32::try_from(pos).unwrap_or(i32::MAX);
    let s = i32::try_from(of).unwrap_or(i32::MAX);
    w.update_relation(&[Relation::PosInSet(p), Relation::SetSize(s)]);
}

#[allow(dead_code)] // wired in later jobs
pub fn way(w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>), keys: &str) {
    if keys.is_empty() {
        w.reset_property(gtk4::AccessibleProperty::KeyShortcuts);
    } else {
        w.update_property(&[Property::KeyShortcuts(keys)]);
    }

    let widget: gtk4::Widget = w.upcast_ref::<gtk4::Widget>().clone();
    let weak = widget.downgrade();

    WAYS.with(|ways| {
        let mut ways = ways.borrow_mut();
        ways.retain(|(wk, _)| wk.upgrade().is_some());
        if keys.is_empty() {
            ways.retain(|(wk, _)| match wk.upgrade() {
                Some(wd) => wd != widget,
                None => false,
            });
        } else {
            let mut found = false;
            for (wk, text) in ways.iter_mut() {
                if let Some(wd) = wk.upgrade() {
                    if wd == widget {
                        *text = keys.to_string();
                        found = true;
                        break;
                    }
                }
            }
            if !found {
                ways.push((weak, keys.to_string()));
            }
        }
    });
}

#[allow(dead_code)] // wired in later jobs
pub fn button<F: Fn() + 'static>(
    w: &(impl IsA<gtk4::Widget> + IsA<gtk4::Accessible>),
    text: &str,
    f: F,
) {
    role(w, AccessibleRole::Button);
    name(w, text);
    w.set_focusable(true);
    w.set_focus_on_click(false);
    w.add_css_class("vaanam-key-focus");

    let controller = gtk4::EventControllerKey::new();
    controller.set_propagation_phase(gtk4::PropagationPhase::Bubble);
    controller.connect_key_pressed(move |_, key, _code, state| {
        let ctrl = state.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
        let alt = state.contains(gtk4::gdk::ModifierType::ALT_MASK);
        let sup = state.contains(gtk4::gdk::ModifierType::SUPER_MASK);
        if ctrl || alt || sup {
            return glib::Propagation::Proceed;
        }
        let hit = key == gtk4::gdk::Key::Return
            || key == gtk4::gdk::Key::KP_Enter
            || key == gtk4::gdk::Key::ISO_Enter
            || key == gtk4::gdk::Key::space;
        if !hit {
            return glib::Propagation::Proceed;
        }
        let _ = crate::crash::guard("a11y key", || f());
        glib::Propagation::Stop
    });
    w.add_controller(controller);
}

#[allow(dead_code)] // wired in later jobs
pub fn say(w: &(impl IsA<gtk4::Accessible> + IsA<gtk4::Widget>), text: &str, urgent: bool) {
    let clean = spoken(text);
    if clean.is_empty() {
        return;
    }

    let now = Instant::now();
    let repeat = LAST_SAY.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((prev, at)) = last.as_ref() {
            if prev == &clean && now.duration_since(*at) < Duration::from_millis(700) {
                return true;
            }
        }
        *last = Some((clean.clone(), now));
        false
    });
    if repeat {
        return;
    }

    SAID.with(|said| {
        let mut said = said.borrow_mut();
        if said.len() >= 40 {
            said.pop_front();
        }
        said.push_back(clean.clone());
    });

    let target: Option<gtk4::Widget> = if w.is_mapped() {
        let widget: gtk4::Widget = w.upcast_ref::<gtk4::Widget>().clone();
        Some(widget)
    } else {
        w.root().and_then(|r| r.downcast::<gtk4::Window>().ok()).map(|win| {
            let widget: gtk4::Widget = win.upcast();
            widget
        })
    };

    let Some(target) = target else {
        return;
    };

    let voice = voice(backend(&target));
    if voice == Voice::Nobody {
        return;
    }
    if let Some(func) = announce_fn().filter(|_| voice == Voice::Announce) {
        let priority: c_int = if urgent { 2 } else { 1 };
        let msg = match std::ffi::CString::new(clean) {
            Ok(s) => s,
            Err(_) => return,
        };
        let ptr = target.as_ptr() as *mut c_void;
        unsafe {
            func(ptr, msg.as_ptr(), priority);
        }
    } else {
        name(&target, &clean);
        target.update_state(&[State::Hidden(false)]);
    }
}

#[allow(dead_code)] // wired in later jobs
pub fn said() -> Vec<String> {
    SAID.with(|said| said.borrow().iter().cloned().collect())
}

#[allow(dead_code)] // wired in later jobs
pub fn spoken(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\n' || ch == '\t' || ch == '\r' {
            s.push(' ');
            continue;
        }
        if ch.is_control() {
            continue;
        }
        match ch {
            '\u{2318}' => s.push_str("Cmd "),
            '\u{21e7}' => s.push_str("Shift "),
            '\u{2303}' => s.push_str("Ctrl "),
            '\u{2325}' => s.push_str("Alt "),
            '\u{21a9}' => s.push_str("Enter"),
            '\u{21e5}' => s.push_str("Tab"),
            '\u{232b}' => s.push_str("Backspace"),
            _ => s.push(ch),
        }
    }

    let chars: Vec<char> = s.chars().collect();
    let mut t = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\u{00b7}' {
            let prev_space = i > 0 && chars[i - 1].is_whitespace();
            let next_space = i + 1 < chars.len() && chars[i + 1].is_whitespace();
            if prev_space && next_space {
                while t.ends_with(' ') {
                    t.pop();
                }
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                t.push_str(", ");
                i = j;
                continue;
            }
        }
        t.push(ch);
        i += 1;
    }

    let mut out = String::with_capacity(t.len());
    let mut last_space = false;
    for ch in t.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    let mut out = out.trim().to_string();

    let letters: Vec<char> = out.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 4 && letters.iter().all(|c| c.is_uppercase()) {
        let mut chars = out.chars();
        if let Some(first) = chars.next() {
            let mut lowered = String::new();
            lowered.extend(first.to_lowercase());
            for c in chars {
                lowered.extend(c.to_lowercase());
            }
            out = lowered;
            if let Some(first) = out.chars().next() {
                let mut cap = String::new();
                cap.extend(first.to_uppercase());
                cap.push_str(&out[first.len_utf8()..]);
                out = cap;
            }
        }
    }

    let words: Vec<String> = out.split(' ').map(map_word).collect();
    let mut res = words.join(" ");
    if res.chars().count() > 300 {
        res = res.chars().take(300).collect();
    }
    res
}

fn map_word(word: &str) -> String {
    if word.contains('+') {
        let parts: Vec<String> = word.split('+').map(map_core).collect();
        return parts.join("+");
    }
    map_core(word)
}

fn map_core(part: &str) -> String {
    let mut core_end = part.len();
    while core_end > 0 {
        let ch = part[..core_end].chars().next_back();
        match ch {
            Some(c) if c.is_alphanumeric() => break,
            _ => core_end -= ch.map(|c| c.len_utf8()).unwrap_or(1),
        }
    }
    let (core, tail) = part.split_at(core_end);
    let lower = core.to_lowercase();
    let mapped = match lower.as_str() {
        "ctrl" => "Ctrl".to_string(),
        "shift" => "Shift".to_string(),
        "alt" => "Alt".to_string(),
        "cmd" => "Cmd".to_string(),
        "ai" => "AI".to_string(),
        "ssh" => "SSH".to_string(),
        _ => {
            if lower.len() >= 2
                && lower.starts_with('f')
                && lower[1..].chars().all(|c| c.is_ascii_digit())
            {
                let mut r = String::from("F");
                r.push_str(&lower[1..]);
                r
            } else if core.chars().count() == 1
                && core.chars().next().map(|c| c.is_ascii_lowercase()).unwrap_or(false)
            {
                core.to_uppercase()
            } else {
                core.to_string()
            }
        }
    };
    let mut out = mapped;
    out.push_str(tail);
    out
}

#[allow(dead_code)] // wired in later jobs
pub fn row_words(title: &str, detail: &str, pos: usize, of: usize) -> String {
    let t = title.trim();
    let d = detail.trim();
    if of == 0 {
        return t.to_string();
    }
    if d.is_empty() {
        format!("{}, {} of {}", t, pos, of)
    } else {
        format!("{}, {}, {} of {}", t, d, pos, of)
    }
}

#[allow(dead_code)] // wired in later jobs
pub fn unspaced(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut spaces = 0usize;
    for ch in trimmed.chars() {
        if ch == ' ' {
            spaces += 1;
            if spaces == 2 && !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
        } else {
            if spaces == 1 && !cur.is_empty() {
                cur.push(' ');
            }
            spaces = 0;
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let mut out_words: Vec<String> = Vec::new();
    let mut letters = 0usize;
    for w in &words {
        let pieces: Vec<&str> = w.split(' ').collect();
        if pieces.iter().any(|p| p.chars().count() != 1) {
            return trimmed.to_string();
        }
        let mut joined = String::new();
        for p in &pieces {
            if let Some(c) = p.chars().next() {
                if c.is_alphabetic() {
                    letters += 1;
                }
                joined.push(c);
            }
        }
        let mut chars = joined.chars();
        let mut cased = String::new();
        if let Some(first) = chars.next() {
            cased.extend(first.to_uppercase());
            for c in chars {
                cased.extend(c.to_lowercase());
            }
        }
        out_words.push(cased);
    }
    if letters < 3 {
        return trimmed.to_string();
    }
    out_words.join(" ")
}

#[allow(dead_code)] // wired in later jobs
pub fn dump(win: &impl IsA<gtk4::Widget>) -> Vec<String> {
    let mut out = Vec::new();
    let root: gtk4::Widget = win.as_ref().clone();
    walk(&root, &root, &mut out);

    let focus = root
        .root()
        .and_then(|r| r.downcast::<gtk4::Window>().ok())
        .and_then(|w| gtk4::prelude::GtkWindowExt::focus(&w));
    if let Some(f) = focus {
        let what = first_class_or_type(&f);
        let role = format!("{:?}", f.accessible_role()).to_lowercase();
        out.push(format!("A11Y focus role={} what={}", role, what));
    } else {
        out.push("A11Y focus none".to_string());
    }
    out.push("A11Y END".to_string());
    out
}

fn walk(widget: &gtk4::Widget, root: &gtk4::Widget, out: &mut Vec<String>) {
    if !widget.is_mapped() {
        return;
    }
    if widget.has_css_class("a11y-skip") {
        return;
    }

    if is_clickable(widget) {
        let what = first_class_or_type(widget);
        let role = if widget.accessible_role() == AccessibleRole::Presentation && has_way(widget) {
            "cell".to_string()
        } else {
            format!("{:?}", widget.accessible_role()).to_lowercase()
        };
        let reach = if is_reachable(widget) { "yes" } else { "no" };
        let (x, y, w, h) = match widget.compute_bounds(root) {
            Some(rect) => (rect.x(), rect.y(), rect.width(), rect.height()),
            None => (0.0, 0.0, 0.0, 0.0),
        };
        out.push(format!(
            "A11Y click what={} role={} reach={} x={} y={} w={} h={}",
            what, role, reach, x, y, w, h
        ));
    }

    let mut child = widget.first_child();
    while let Some(c) = child {
        walk(&c, root, out);
        child = c.next_sibling();
    }
}

fn is_clickable(widget: &gtk4::Widget) -> bool {
    let type_name = widget.type_().name();
    let skip_types = [
        "GtkButton",
        "GtkEntry",
        "GtkText",
        "GtkSwitch",
        "GtkScale",
        "GtkScrolledWindow",
        "GtkDropDown",
        "GtkLabel",
        "GtkWindow",
        "GtkApplicationWindow",
        "GtkWindowHandle",
        "GtkPopover",
        "GtkListView",
        "GtkListBox",
        "GtkFlowBox",
        "GtkTextView",
        "GtkPaned",
        "GtkListItemWidget",
        "GtkListBoxRow",
        "GtkFlowBoxChild",
        "GtkRange",
        "GtkTreeExpander",
        "VteTerminal",
    ];
    if skip_types.contains(&type_name) {
        return false;
    }

    let controllers = widget.observe_controllers();
    let n = controllers.n_items();
    for i in 0..n {
        let item = controllers.item(i);
        let Some(obj) = item else { continue };
        let is_click = obj.is::<gtk4::GestureClick>() || obj.is::<gtk4::GestureLongPress>();
        if !is_click {
            continue;
        }
        if let Ok(click) = obj.clone().downcast::<gtk4::GestureClick>() {
            if click.propagation_phase() == gtk4::PropagationPhase::None {
                continue;
            }
        }
        if let Ok(long) = obj.downcast::<gtk4::GestureLongPress>() {
            if long.propagation_phase() == gtk4::PropagationPhase::None {
                continue;
            }
        }
        return true;
    }
    false
}

fn first_class_or_type(widget: &gtk4::Widget) -> String {
    let classes = widget.css_classes();
    if let Some(c) = classes.first() {
        return c.to_string();
    }
    widget.type_().name().replace(' ', "_")
}

fn is_reachable(widget: &gtk4::Widget) -> bool {
    if widget.is_focusable() {
        return true;
    }
    if has_way(widget) {
        return true;
    }
    if is_row_role(widget) {
        return true;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if has_way(&c) || is_row_role(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    let mut parent = widget.parent();
    for _ in 0..3 {
        if let Some(p) = parent {
            if has_way(&p) || is_row_role(&p) {
                return true;
            }
            parent = p.parent();
        } else {
            break;
        }
    }
    false
}

fn has_way(widget: &gtk4::Widget) -> bool {
    WAYS.with(|ways| {
        ways.borrow().iter().any(|(wk, _)| {
            wk.upgrade().map(|w| w == *widget).unwrap_or(false)
        })
    })
}

fn is_row_role(widget: &gtk4::Widget) -> bool {
    matches!(
        widget.accessible_role(),
        AccessibleRole::ListItem
            | AccessibleRole::Option
            | AccessibleRole::Row
            | AccessibleRole::Tab
            | AccessibleRole::GridCell
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_backend_that_can_announce_is_called() {
        assert_eq!(voice(Some("GtkAtSpiContext")), Voice::Announce);
        // Homebrew on macOS, and GTK_A11Y=test on Linux: announce is a null pointer there.
        assert_eq!(voice(Some("GtkTestATContext")), Voice::Nobody);
        assert_eq!(voice(None), Voice::Nobody);
        assert_eq!(voice(Some("GtkAccessKitContext")), Voice::Rename);
        assert_eq!(voice(Some("GtkSomeNewContext")), Voice::Rename);
    }

    #[test]
    fn spoken_zen() {
        assert_eq!(spoken("ZEN  ·  ESC TO LEAVE"), "Zen, esc to leave");
    }

    #[test]
    fn spoken_next_time() {
        assert_eq!(
            spoken("NEXT TIME  ·  CTRL+SHIFT+H  ·  SIDE PANEL"),
            "Next time, Ctrl+Shift+H, side panel"
        );
    }

    #[test]
    fn spoken_keeps_mixed_case() {
        assert_eq!(spoken("Nord kept"), "Nord kept");
    }

    #[test]
    fn spoken_keeps_short() {
        assert_eq!(spoken("3 of 17"), "3 of 17");
    }

    #[test]
    fn spoken_ai_short() {
        assert_eq!(spoken("AI"), "AI");
    }

    #[test]
    fn spoken_empty() {
        assert_eq!(spoken(""), "");
    }

    #[test]
    fn spoken_truncates_chars() {
        let s: String = std::iter::repeat('ä').take(400).collect();
        let out = spoken(&s);
        assert_eq!(out.chars().count(), 300);
    }

    #[test]
    fn unspaced_aurora() {
        assert_eq!(unspaced("A U R O R A"), "Aurora");
    }

    #[test]
    fn unspaced_kolam() {
        assert_eq!(unspaced("K O L A M   N I G H T"), "Kolam Night");
    }

    #[test]
    fn unspaced_plain() {
        assert_eq!(unspaced("  hello world  "), "hello world");
    }

    #[test]
    fn row_words_full() {
        assert_eq!(row_words("Nord", "dark", 3, 28), "Nord, dark, 3 of 28");
    }

    #[test]
    fn row_words_no_detail() {
        assert_eq!(row_words("Nord", "", 3, 28), "Nord, 3 of 28");
    }

    #[test]
    fn row_words_zero_of() {
        assert_eq!(row_words("Nord", "dark", 3, 0), "Nord");
    }

    #[test]
    fn spoken_control_chars() {
        assert_eq!(spoken("a\u{0007}b\nc"), "ab C");
    }

    #[test]
    fn spoken_symbols() {
        assert_eq!(spoken("⌘ ⇧ ⌃ ⌥ ↩ ⇥ ⌫"), "Cmd Shift Ctrl Alt Enter Tab Backspace");
    }
}
