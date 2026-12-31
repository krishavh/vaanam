
// FindBar: floating scrollback search bar for the Rust window.
// It knows nothing about the terminal: the window connects the callbacks.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Entry, Label, Orientation, ToggleButton};

type ChangedCb = Rc<RefCell<Option<Rc<dyn Fn(&str, FindOpts) -> String>>>>;
type StepCb = Rc<RefCell<Option<Rc<dyn Fn(bool) -> String>>>>;
type EnterCb = Rc<RefCell<Option<Rc<dyn Fn() -> bool>>>>;
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindOpts {
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub all: bool,
}

const CSS: &str = r#"
.vfind-root {
    background-color: rgba(8, 11, 20, 0.90);
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.10);
    padding: 6px 8px;
}
.vfind-entry {
    background-color: transparent;
    border: none;
    border-bottom: 1px solid alpha(currentColor, 0.18);
    box-shadow: none;
    outline: none;
    color: #e8ecf4;
}
.vfind-entry:focus {
    background-color: transparent;
    border: none;
    border-bottom: 1px solid alpha(currentColor, 0.18);
    box-shadow: none;
}
.vfind-entry selection {
    background-color: alpha(currentColor, 0.25);
    color: inherit;
}
.vfind-status {
    color: rgba(232, 236, 244, 0.60);
    font-size: 10pt;
}
.vfind-btn {
    min-width: 22px;
    min-height: 22px;
    padding: 0 4px;
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: #e8ecf4;
}
.vfind-btn:hover {
    background-color: rgba(255, 255, 255, 0.08);
}
.vfind-btn:checked {
    background-color: rgba(255, 255, 255, 0.18);
}
.vfind-opt {
    opacity: 0.7;
}
.vfind-opt:checked {
    opacity: 1.0;
}
"#;

thread_local! {
    static CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

/// First line of `s`, at most 200 characters.
fn clean_initial(s: &str) -> String {
    let first = s.lines().next().unwrap_or("");
    first.chars().take(200).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum KeyAction {
    Close,
    Step(bool),
    Option(char),
}

fn key_action(name: &str, shift: bool, alt: bool) -> Option<KeyAction> {
    if alt {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "r" => return Some(KeyAction::Option('r')),
            "c" => return Some(KeyAction::Option('c')),
            "w" => return Some(KeyAction::Option('w')),
            "a" => return Some(KeyAction::Option('a')),
            _ => {}
        }
    }
    match name {
        "Escape" => Some(KeyAction::Close),
        "Return" | "KP_Enter" => Some(KeyAction::Step(shift)),
        "Up" => Some(KeyAction::Step(false)),
        "Down" => Some(KeyAction::Step(true)),
        _ => None,
    }
}

fn make_button(label: &str) -> Button {
    let b = Button::with_label(label);
    b.add_css_class("flat");
    b.add_css_class("vfind-btn");
    b.add_css_class("vaanam-key-focus");
    b.set_has_frame(false);
    b.set_valign(Align::Center);
    b.set_focus_on_click(false);
    b
}

fn make_toggle(label: &str, tooltip: &str) -> ToggleButton {
    let b = ToggleButton::with_label(label);
    b.add_css_class("flat");
    b.add_css_class("vfind-btn");
    b.add_css_class("vfind-opt");
    b.add_css_class("vaanam-key-focus");
    b.set_has_frame(false);
    b.set_valign(Align::Center);
    b.set_focus_on_click(false);
    b.set_tooltip_text(Some(tooltip));
    b
}

pub struct FindBar {
    root: GtkBox,
    entry: Entry,
    status: Label,
    regex_btn: ToggleButton,
    case_btn: ToggleButton,
    word_btn: ToggleButton,
    all_btn: ToggleButton,
    open: RefCell<bool>,
    opening: Cell<bool>,
    suppress_toggle: Cell<bool>,
    last_status: RefCell<String>,
    _css: gtk4::CssProvider, // keeps the provider alive
    changed_cb: ChangedCb,
    step_cb: StepCb,
    enter_cb: EnterCb,
    closed_cb: ClosedCb,
}

impl FindBar {
    pub fn new() -> Rc<FindBar> {
        let root = GtkBox::new(Orientation::Horizontal, 6);
        root.add_css_class("vfind-root");
        root.set_halign(Align::End);
        root.set_valign(Align::Start);
        root.set_margin_top(14);
        root.set_margin_end(18);
        root.set_visible(false);
        crate::a11y::part(&root, gtk4::AccessibleRole::Search, "Find in the text");

        let entry = Entry::new();
        entry.add_css_class("vfind-entry");
        entry.set_placeholder_text(Some("Find"));
        entry.set_size_request(260, -1);
        entry.set_has_frame(false);
        entry.set_valign(Align::Center);
        crate::a11y::name(&entry, "Find");

        let status = Label::new(Some(""));
        status.add_css_class("vfind-status");
        status.set_valign(Align::Center);
        status.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        status.set_max_width_chars(34);
        crate::a11y::role(&status, gtk4::AccessibleRole::Status);

        let regex_btn = make_toggle(".*", "Regular expression (Alt+R)");
        let case_btn = make_toggle("Aa", "Upper and lower case count (Alt+C)");
        let word_btn = make_toggle("W", "Whole word (Alt+W)");
        let all_btn = make_toggle("All tabs", "Search in all tabs (Alt+A)");
        crate::a11y::name(&regex_btn, "Regular expression");
        crate::a11y::name(&case_btn, "Upper and lower case count");
        crate::a11y::name(&word_btn, "Whole word");
        crate::a11y::name(&all_btn, "Search in all tabs");

        let up = make_button("\u{2191}");
        let down = make_button("\u{2193}");
        let close = make_button("\u{2715}");
        crate::a11y::name(&up, "Previous hit");
        crate::a11y::name(&down, "Next hit");
        crate::a11y::name(&close, "Close the find bar");

        root.append(&entry);
        root.append(&regex_btn);
        root.append(&case_btn);
        root.append(&word_btn);
        root.append(&all_btn);
        root.append(&status);
        root.append(&up);
        root.append(&down);
        root.append(&close);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css, CSS);
        CSS_LOADED.with(|flag| {
            let mut loaded = flag.borrow_mut();
            if !*loaded {
                if let Some(display) = gtk4::gdk::Display::default() {
                    gtk4::style_context_add_provider_for_display(
                        &display,
                        &css,
                        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                    );
                }
                *loaded = true;
            }
        });

        let bar = Rc::new(FindBar {
            root,
            entry: entry.clone(),
            status,
            regex_btn: regex_btn.clone(),
            case_btn: case_btn.clone(),
            word_btn: word_btn.clone(),
            all_btn: all_btn.clone(),
            open: RefCell::new(false),
            opening: Cell::new(false),
            suppress_toggle: Cell::new(false),
            last_status: RefCell::new(String::new()),
            _css: css,
            changed_cb: Rc::new(RefCell::new(None)),
            step_cb: Rc::new(RefCell::new(None)),
            enter_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
        });

        {
            let weak = Rc::downgrade(&bar);
            entry.connect_changed(move |e| {
 crate::crash::guard("changed", || {
                if let Some(bar_c) = weak.upgrade() {
                    if bar_c.opening.get() {
                        return;
                    }
                    let text = e.text().to_string();
                    bar_c.on_changed(&text);
                }
            });
});
        }

        for btn in [&regex_btn, &case_btn, &word_btn, &all_btn] {
            let weak = Rc::downgrade(&bar);
            btn.connect_toggled(move |_| {
 crate::crash::guard("toggled", || {
                if let Some(bar_c) = weak.upgrade() {
                    if bar_c.suppress_toggle.get() {
                        return;
                    }
                    let text = bar_c.entry.text().to_string();
                    bar_c.on_changed(&text);
                }
            });
});
        }

        {
            let weak = Rc::downgrade(&bar);
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                let name = keyval.name().map(|s| s.to_string()).unwrap_or_default();
                let shift = mods.contains(gtk4::gdk::ModifierType::SHIFT_MASK);
                let alt = mods.contains(gtk4::gdk::ModifierType::ALT_MASK)
                    && !mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
                let action = match key_action(&name, shift, alt) {
                    Some(a) => a,
                    None => return glib::Propagation::Proceed,
                };
                let Some(bar_c) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                match action {
                    KeyAction::Close => bar_c.close(),
                    KeyAction::Step(forward) => {
                        if name == "Return" || name == "KP_Enter" {
                            bar_c.enter(forward);
                        } else {
                            bar_c.step(forward);
                        }
                    }
                    KeyAction::Option(ch) => bar_c.toggle_option(ch),
                }
                glib::Propagation::Stop
            }).unwrap_or(glib::Propagation::Proceed));
            entry.add_controller(key_ctl);
        }

        {
            let weak = Rc::downgrade(&bar);
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, _mods| crate::crash::guard("key_pressed", || {
                if keyval == gtk4::gdk::Key::Escape {
                    if let Some(bar_c) = weak.upgrade() {
                        bar_c.close();
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            bar.root.add_controller(key_ctl);
        }

        {
            let weak = Rc::downgrade(&bar);
            up.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(bar_c) = weak.upgrade() {
                    bar_c.step(false);
                }
            });
});
        }
        {
            let weak = Rc::downgrade(&bar);
            down.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(bar_c) = weak.upgrade() {
                    bar_c.step(true);
                }
            });
});
        }
        {
            let weak = Rc::downgrade(&bar);
            close.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(bar_c) = weak.upgrade() {
                    bar_c.close();
                }
            });
});
        }

        bar
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    /// Shows the bar, puts `initial` in the entry, selects all of it and takes focus.
    pub fn open(&self, initial: &str) {
        if self.opening.get() {
            return;
        }
        self.opening.set(true);
        *self.open.borrow_mut() = true;
        self.root.set_visible(true);
        let clean = clean_initial(initial);
        self.entry.set_text(&clean);
        self.entry.select_region(0, -1);
        self.entry.grab_focus();
        self.on_changed(&clean);
        self.opening.set(false);
    }

    /// Gives the keyboard back to the entry without changing its selection.
    pub fn refocus(&self) {
        if *self.open.borrow() {
            self.entry.grab_focus_without_selecting();
        }
    }

    pub fn opts(&self) -> FindOpts {
        FindOpts {
            regex: self.regex_btn.is_active(),
            case: self.case_btn.is_active(),
            word: self.word_btn.is_active(),
            all: self.all_btn.is_active(),
        }
    }

    pub fn set_opts(&self, o: FindOpts) {
        if self.opts() == o {
            return;
        }
        self.suppress_toggle.set(true);
        self.regex_btn.set_active(o.regex);
        self.case_btn.set_active(o.case);
        self.word_btn.set_active(o.word);
        self.all_btn.set_active(o.all);
        self.suppress_toggle.set(false);
        if *self.open.borrow() {
            let text = self.entry.text().to_string();
            self.on_changed(&text);
        }
    }

    fn toggle_option(&self, ch: char) {
        match ch {
            'r' => self.regex_btn.set_active(!self.regex_btn.is_active()),
            'c' => self.case_btn.set_active(!self.case_btn.is_active()),
            'w' => self.word_btn.set_active(!self.word_btn.is_active()),
            'a' => self.all_btn.set_active(!self.all_btn.is_active()),
            _ => {}
        }
    }

    /// Hides the bar and calls the `closed` callback once.
    pub fn close(&self) {
        if !*self.open.borrow() {
            return;
        }
        *self.open.borrow_mut() = false;
        self.root.set_visible(false);
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn text(&self) -> String {
        self.entry.text().to_string()
    }

    /// `changed(text, opts) -> String`: called when the text or an option changes;
    /// returns the status text to show.
    pub fn connect_changed<F: Fn(&str, FindOpts) -> String + 'static>(&self, f: F) {
        *self.changed_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// `step(forward) -> String`: move to the next match down (true) or up (false);
    /// returns the status text to show.
    pub fn connect_step<F: Fn(bool) -> String + 'static>(&self, f: F) {
        *self.step_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// `enter() -> bool`: called on Return; returns true when it handled the key.
    pub fn connect_enter<F: Fn() -> bool + 'static>(&self, f: F) {
        *self.enter_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// For the script runner: the same as the keys.
    pub fn step(&self, forward: bool) {
        let cb = self.step_cb.borrow().clone();
        let status = match cb {
            Some(f) => f(forward),
            None => String::new(),
        };
        self.set_status(&status);
    }

    /// Return in the entry: the enter callback first, then `step` when it did not handle it.
    pub fn enter(&self, shift: bool) {
        let cb = self.enter_cb.borrow().clone();
        let handled = match cb {
            Some(f) => f(),
            None => false,
        };
        if !handled {
            self.step(shift);
        }
    }

    /// `FIND open=true text="err" status="3 of 17" opts=rw`
    pub fn dump(&self) -> String {
        let open = *self.open.borrow();
        let text = self.text();
        let status = self.status.text().to_string();
        let o = self.opts();
        let mut letters = String::new();
        if o.regex {
            letters.push('r');
        }
        if o.case {
            letters.push('c');
        }
        if o.word {
            letters.push('w');
        }
        if o.all {
            letters.push('a');
        }
        if letters.is_empty() {
            letters.push('-');
        }
        format!(
            "FIND open={} text={:?} status={:?} opts={}",
            open, text, status, letters
        )
    }

    fn on_changed(&self, text: &str) {
        let cb = self.changed_cb.borrow().clone();
        let opts = self.opts();
        let status = match cb {
            Some(f) => f(text, opts),
            None => String::new(),
        };
        self.set_status(&status);
    }

    pub fn set_status(&self, text: &str) {
        self.status.set_text(text);
        let spoken = spoken_status(text);
        if spoken.is_empty() {
            return;
        }
        let changed = {
            let mut last = self.last_status.borrow_mut();
            if *last == spoken {
                false
            } else {
                *last = spoken.clone();
                true
            }
        };
        if changed {
            crate::a11y::say(&self.entry, &spoken, false);
        }
    }
}

fn spoken_status(text: &str) -> String {
    if text.contains("searching") {
        return String::new();
    }
    if text.eq_ignore_ascii_case("no match") {
        "No match".to_string()
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_return_steps_backward() {
        assert_eq!(key_action("Return", false, false), Some(KeyAction::Step(false)));
    }

    #[test]
    fn key_shift_return_steps_forward() {
        assert_eq!(key_action("Return", true, false), Some(KeyAction::Step(true)));
    }

    #[test]
    fn key_kp_enter_steps() {
        assert_eq!(key_action("KP_Enter", false, false), Some(KeyAction::Step(false)));
    }

    #[test]
    fn key_escape_closes() {
        assert_eq!(key_action("Escape", false, false), Some(KeyAction::Close));
    }

    #[test]
    fn key_letter_is_ignored() {
        assert_eq!(key_action("a", false, false), None);
    }

    #[test]
    fn key_alt_r_is_option() {
        assert_eq!(key_action("r", false, true), Some(KeyAction::Option('r')));
        assert_eq!(key_action("R", false, true), Some(KeyAction::Option('r')));
    }

    #[test]
    fn key_alt_c_w_a_are_options() {
        assert_eq!(key_action("c", false, true), Some(KeyAction::Option('c')));
        assert_eq!(key_action("w", false, true), Some(KeyAction::Option('w')));
        assert_eq!(key_action("a", false, true), Some(KeyAction::Option('a')));
    }

    #[test]
    fn key_alt_other_is_ignored() {
        assert_eq!(key_action("x", false, true), None);
    }

    #[test]
    fn clean_initial_first_line_only() {
        assert_eq!(clean_initial("err\nsecond"), "err");
        assert_eq!(clean_initial("one\r\ntwo"), "one");
    }

    #[test]
    fn clean_initial_caps_at_200_chars() {
        let long = "x".repeat(250);
        assert_eq!(clean_initial(&long).chars().count(), 200);
    }

    #[test]
    fn clean_initial_keeps_unicode() {
        let s = "\u{00e9}".repeat(250);
        assert_eq!(clean_initial(&s).chars().count(), 200);
    }

    #[test]
    fn spoken_status_skips_searching() {
        assert_eq!(spoken_status("3 of 17 \u{00b7} searching 40 %"), "");
        assert_eq!(spoken_status("searching 40 %"), "");
        assert_eq!(spoken_status("2 of 2"), "2 of 2");
        assert_eq!(spoken_status("no match"), "No match");
    }
}
