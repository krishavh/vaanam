
// FindBar: floating scrollback search bar for the Rust window.
// It knows nothing about the terminal: the window connects the callbacks.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Entry, Label, Orientation};

type ChangedCb = Rc<RefCell<Option<Rc<dyn Fn(&str) -> bool>>>>;
type StepCb = Rc<RefCell<Option<Rc<dyn Fn(bool) -> bool>>>>;
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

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
"#;

thread_local! {
    static CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

/// Status text rule: "no match" only when the text is not empty and nothing was found.
fn status_for(text: &str, found: bool) -> &'static str {
    if text.is_empty() || found {
        ""
    } else {
        "no match"
    }
}

#[derive(Debug, PartialEq, Eq)]
enum KeyAction {
    Close,
    Step(bool),
}

fn key_action(name: &str, shift: bool) -> Option<KeyAction> {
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
    b.set_has_frame(false);
    b.set_valign(Align::Center);
    b.set_focus_on_click(false);
    b.set_can_focus(false);
    b
}

pub struct FindBar {
    root: GtkBox,
    entry: Entry,
    status: Label,
    open: RefCell<bool>,
    _css: gtk4::CssProvider, // keeps the provider alive
    changed_cb: ChangedCb,
    step_cb: StepCb,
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

        let entry = Entry::new();
        entry.add_css_class("vfind-entry");
        entry.set_placeholder_text(Some("Find"));
        entry.set_size_request(260, -1);
        entry.set_has_frame(false);
        entry.set_valign(Align::Center);

        let status = Label::new(Some(""));
        status.add_css_class("vfind-status");
        status.set_valign(Align::Center);

        let up = make_button("\u{2191}");
        let down = make_button("\u{2193}");
        let close = make_button("\u{2715}");

        root.append(&entry);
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
            open: RefCell::new(false),
            _css: css,
            changed_cb: Rc::new(RefCell::new(None)),
            step_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
        });

        {
            let weak = Rc::downgrade(&bar);
            entry.connect_changed(move |e| {
 crate::crash::guard("changed", || {
                if let Some(bar_c) = weak.upgrade() {
                    let text = e.text().to_string();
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
                let action = match key_action(&name, shift) {
                    Some(a) => a,
                    None => return glib::Propagation::Proceed,
                };
                let Some(bar_c) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                match action {
                    KeyAction::Close => bar_c.close(),
                    KeyAction::Step(forward) => {
                        bar_c.step(forward);
                    }
                }
                glib::Propagation::Stop
            }).unwrap_or(glib::Propagation::Proceed));
            entry.add_controller(key_ctl);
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
        *self.open.borrow_mut() = true;
        self.root.set_visible(true);
        self.entry.set_text(initial);
        self.entry.select_region(0, -1);
        self.entry.grab_focus();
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

    /// `changed(text) -> bool`: called when the text changes; returns "a match was found".
    pub fn connect_changed<F: Fn(&str) -> bool + 'static>(&self, f: F) {
        *self.changed_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// `step(forward) -> bool`: move to the next match down (true) or up (false).
    pub fn connect_step<F: Fn(bool) -> bool + 'static>(&self, f: F) {
        *self.step_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// For the script runner: the same as the keys.
    pub fn step(&self, forward: bool) -> bool {
        let cb = self.step_cb.borrow().clone();
        let found = match cb {
            Some(f) => f(forward),
            None => false,
        };
        let text = self.entry.text().to_string();
        self.set_status(status_for(&text, found));
        found
    }

    /// `FIND open=true text="err" status="no match"`
    pub fn dump(&self) -> String {
        let open = *self.open.borrow();
        let text = self.text();
        let status = self.status.text().to_string();
        format!("FIND open={} text={:?} status={:?}", open, text, status)
    }

    fn on_changed(&self, text: &str) {
        let cb = self.changed_cb.borrow().clone();
        let found = match cb {
            Some(f) => f(text),
            None => false,
        };
        self.set_status(status_for(text, found));
    }

    fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_empty_text_is_empty() {
        assert_eq!(status_for("", false), "");
        assert_eq!(status_for("", true), "");
    }

    #[test]
    fn status_found_is_empty() {
        assert_eq!(status_for("err", true), "");
    }

    #[test]
    fn status_not_found_is_no_match() {
        assert_eq!(status_for("err", false), "no match");
    }

    #[test]
    fn key_return_steps_backward() {
        assert_eq!(key_action("Return", false), Some(KeyAction::Step(false)));
    }

    #[test]
    fn key_shift_return_steps_forward() {
        assert_eq!(key_action("Return", true), Some(KeyAction::Step(true)));
    }

    #[test]
    fn key_kp_enter_steps() {
        assert_eq!(key_action("KP_Enter", false), Some(KeyAction::Step(false)));
    }

    #[test]
    fn key_escape_closes() {
        assert_eq!(key_action("Escape", false), Some(KeyAction::Close));
    }

    #[test]
    fn key_letter_is_ignored() {
        assert_eq!(key_action("a", false), None);
    }
}
