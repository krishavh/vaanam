
// AskBar: the AI card for asking for a command or reading an explanation.
// It knows nothing about the AI client or the terminal: the window connects the callbacks.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, Align, Box as GtkBox, Entry, Label, Orientation, PolicyType, ScrolledWindow};

type AskCb = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;
type UseCb = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

const CSS_BASE: &str = r#"
.vask-root {
    background-color: rgba(8, 11, 20, 0.92);
    border-radius: 16px;
    border: 1px solid rgba(255, 255, 255, 0.10);
    padding: 14px 16px;
}
.vask-title {
    font-size: 8.5pt;
    letter-spacing: 2px;
    font-weight: 600;
}
.vask-entry {
    background-color: transparent;
    border: none;
    border-bottom: 1px solid alpha(currentColor, 0.18);
    box-shadow: none;
    outline: none;
    color: #e8ecf4;
    font-size: 11pt;
    padding: 2px 0;
}
.vask-entry:focus {
    background-color: transparent;
    border: none;
    border-bottom: 1px solid alpha(currentColor, 0.18);
    box-shadow: none;
}
.vask-entry selection {
    background-color: alpha(currentColor, 0.25);
    color: inherit;
}
.vask-answer {
    color: #e8ecf4;
    font-size: 11pt;
}
.vask-mono {
    font-family: monospace;
}
.vask-explain {
    color: #e8ecf4;
    font-size: 10.5pt;
}
.vask-hint {
    color: rgba(232, 236, 244, 0.60);
    font-size: 9pt;
}
.vask-error {
    color: #f0a070;
    font-size: 9pt;
}
"#;

thread_local! {
    static CSS_LOADED: RefCell<bool> = RefCell::new(false);
}

fn hint_for(mode: &str, busy: bool, has_command: bool, has_text: bool, error: &str) -> String {
    if mode == "explain" {
        if !error.is_empty() {
            return format!("{}  \u{00b7}  esc close", error);
        }
        if busy && !has_text {
            return "asking the AI \u{2026} \u{00b7} esc close".to_string();
        }
        return "esc close".to_string();
    }
    if mode != "ask" {
        return String::new();
    }
    if !error.is_empty() {
        return error.to_string();
    }
    if busy {
        return "thinking\u{2026}".to_string();
    }
    if has_command {
        return format!("\u{23ce} put it on the line  \u{00b7}  {} ask again  \u{00b7}  esc close", crate::os::answer_sign());
    }
    "\u{23ce} ask  \u{00b7}  esc close".to_string()
}

fn is_note(command: &str) -> bool {
    command.starts_with('#')
}

fn looks_like_code(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with("$ ") || t.starts_with("# ") || t.starts_with("> ") {
        return true;
    }
    if t.starts_with("./") || t.starts_with("/") || t.starts_with("~/") {
        return true;
    }
    let first = t.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "sudo" | "cd" | "ls" | "git" | "apt" | "apt-get" | "dnf" | "pacman" | "yum"
            | "systemctl" | "docker" | "kubectl" | "ssh" | "scp" | "curl" | "wget"
            | "grep" | "find" | "chmod" | "chown" | "mkdir" | "rm" | "cp" | "mv"
            | "tar" | "make" | "cargo" | "python" | "python3" | "pip" | "pip3"
            | "npm" | "node" | "vim" | "nano" | "echo" | "cat" | "sed" | "awk"
    )
}

fn explain_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let escaped = glib::markup_escape_text(line);
        if looks_like_code(line) {
            out.push_str("<span font_family=\"monospace\">");
            out.push_str(&escaped);
            out.push_str("</span>");
        } else {
            out.push_str(&escaped);
        }
    }
    out
}

pub struct AskBar {
    root: GtkBox,
    title: Label,
    entry: Entry,
    answer_label: Label,
    explain_scroll: ScrolledWindow,
    explain_label: Label,
    hint: Label,
    open: RefCell<bool>,
    mode: RefCell<&'static str>,
    busy: RefCell<bool>,
    command: RefCell<Option<String>>,
    answer_text: RefCell<String>,
    error: RefCell<String>,
    accent: RefCell<String>,
    css: gtk4::CssProvider,
    ask_cb: AskCb,
    use_cb: UseCb,
    closed_cb: ClosedCb,
}

impl AskBar {
    pub fn new() -> Rc<AskBar> {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("vask-root");
        root.set_halign(Align::Center);
        root.set_valign(Align::Start);
        root.set_margin_top(72);
        root.set_size_request(560, -1);
        root.set_visible(false);
        root.set_focusable(true);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "Ask AI");

        let title = Label::new(Some("ASK AI"));
        title.add_css_class("vask-title");
        title.set_xalign(0.0);
        title.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&title);

        let entry = Entry::new();
        entry.add_css_class("vask-entry");
        entry.set_placeholder_text(Some("Say what you want to do, then Enter"));
        entry.set_has_frame(false);
        entry.set_hexpand(true);
        crate::a11y::name(&entry, "Say what you want to do");
        root.append(&entry);

        let answer_label = Label::new(Some(""));
        answer_label.add_css_class("vask-answer");
        answer_label.set_xalign(0.0);
        answer_label.set_hexpand(true);
        answer_label.set_wrap(true);
        answer_label.set_wrap_mode(pango::WrapMode::WordChar);
        answer_label.set_selectable(false);
        answer_label.set_ellipsize(pango::EllipsizeMode::None);
        root.append(&answer_label);

        let explain_scroll = ScrolledWindow::new();
        explain_scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        explain_scroll.set_min_content_height(60);
        explain_scroll.set_max_content_height(320);
        explain_scroll.set_propagate_natural_height(true);
        explain_scroll.set_vexpand(true);
        explain_scroll.set_visible(false);

        let explain_label = Label::new(Some(""));
        explain_label.add_css_class("vask-explain");
        explain_label.set_xalign(0.0);
        explain_label.set_hexpand(true);
        explain_label.set_wrap(true);
        explain_label.set_wrap_mode(pango::WrapMode::WordChar);
        explain_label.set_selectable(false);
        explain_label.set_ellipsize(pango::EllipsizeMode::None);
        explain_scroll.set_child(Some(&explain_label));
        root.append(&explain_scroll);

        let hint = Label::new(Some(""));
        hint.add_css_class("vask-hint");
        hint.set_xalign(0.0);
        hint.set_ellipsize(pango::EllipsizeMode::End);
        root.append(&hint);

        let css = gtk4::CssProvider::new();
        crate::omarchy::style(&css, CSS_BASE);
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

        let bar = Rc::new(AskBar {
            root,
            title,
            entry: entry.clone(),
            answer_label,
            explain_scroll,
            explain_label,
            hint,
            open: RefCell::new(false),
            mode: RefCell::new("closed"),
            busy: RefCell::new(false),
            command: RefCell::new(None),
            answer_text: RefCell::new(String::new()),
            error: RefCell::new(String::new()),
            accent: RefCell::new("#7fe0c0".to_string()),
            css,
            ask_cb: Rc::new(RefCell::new(None)),
            use_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
        });

        {
            let bar_c = bar.clone();
            entry.connect_changed(move |_e| {
 crate::crash::guard("changed", || {
                bar_c.on_entry_changed();
            });
});
        }

        {
            let bar_c = bar.clone();
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
                if keyval == gtk4::gdk::Key::Escape {
                    bar_c.close();
                    return glib::Propagation::Stop;
                }
                if keyval == gtk4::gdk::Key::Return
                    || keyval == gtk4::gdk::Key::KP_Enter
                    || keyval == gtk4::gdk::Key::ISO_Enter
                {
                    // The same key as at the prompt: Ctrl+Enter, on a Mac Cmd+Enter.
                    let ctrl = if crate::os::is_mac() {
                        mods.intersects(gtk4::gdk::ModifierType::META_MASK | gtk4::gdk::ModifierType::SUPER_MASK)
                    } else {
                        mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                    };
                    bar_c.handle_enter(ctrl);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            entry.add_controller(key_ctl);
        }

        {
            let bar_c = bar.clone();
            entry.connect_activate(move |_e| {
 crate::crash::guard("activate", || {
                if !bar_c.is_open() {
                    return;
                }
                bar_c.handle_enter(false);
            });
});
        }

        {
            let bar_c = bar.clone();
            let key_ctl = gtk4::EventControllerKey::new();
            key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            key_ctl.connect_key_pressed(move |_c, keyval, _keycode, _mods| crate::crash::guard("key_pressed", || {
                if keyval == gtk4::gdk::Key::Escape {
                    bar_c.close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            bar.root.add_controller(key_ctl);
        }

        bar.set_accent("#7fe0c0");
        bar.update_hint();
        bar
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        let css = format!(
            "{}\n.vask-title {{ color: {}; }}\n.vask-entry selection {{ background-color: alpha({}, 0.35); color: inherit; }}",
            CSS_BASE, hex, hex
        );
        crate::omarchy::style(&self.css, &css);
        self.update_title();
    }

    pub fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    pub fn open_ask(&self) {
        *self.open.borrow_mut() = true;
        *self.mode.borrow_mut() = "ask";
        *self.busy.borrow_mut() = false;
        *self.command.borrow_mut() = None;
        *self.answer_text.borrow_mut() = String::new();
        *self.error.borrow_mut() = String::new();

        self.entry.set_text("");
        self.set_answer_text("");
        self.answer_label.remove_css_class("vask-mono");
        self.set_explain_text("");
        self.entry.set_visible(true);
        self.answer_label.set_visible(true);
        self.explain_scroll.set_visible(false);
        crate::a11y::name(&self.root, "Ask AI");
        self.update_title();
        self.update_hint();
        self.root.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn open_explain(&self) {
        *self.open.borrow_mut() = true;
        *self.mode.borrow_mut() = "explain";
        *self.busy.borrow_mut() = true;
        *self.command.borrow_mut() = None;
        *self.answer_text.borrow_mut() = String::new();
        *self.error.borrow_mut() = String::new();

        self.entry.set_text("");
        self.set_answer_text("");
        self.set_explain_text("");
        self.entry.set_visible(false);
        self.answer_label.set_visible(false);
        self.explain_scroll.set_visible(true);
        crate::a11y::name(&self.root, "Explain the last output");
        self.update_title();
        self.update_hint();
        self.root.set_visible(true);
        self.root.grab_focus();
    }

    pub fn close(&self) {
        if !*self.open.borrow() {
            return;
        }
        *self.open.borrow_mut() = false;
        *self.mode.borrow_mut() = "closed";
        *self.busy.borrow_mut() = false;
        self.root.set_visible(false);
        if !self.entry.text().is_empty() {
            self.entry.set_text("");
        }
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn set_busy(&self, busy: bool) {
        *self.busy.borrow_mut() = busy;
        if busy {
            crate::a11y::say(&self.root, "Asking", false);
        } else if *self.mode.borrow() == "explain" {
            let text = self.answer_text.borrow().clone();
            if !text.is_empty() {
                let first: String = text.chars().take(280).collect();
                crate::a11y::say(&self.root, &first, false);
            }
        }
        self.update_hint();
    }

    pub fn set_command(&self, command: &str) {
        if *self.mode.borrow() != "ask" {
            return;
        }
        *self.busy.borrow_mut() = false;
        *self.error.borrow_mut() = String::new();
        if is_note(command) {
            *self.command.borrow_mut() = None;
            *self.answer_text.borrow_mut() = command.to_string();
            self.answer_label.remove_css_class("vask-mono");
            self.set_answer_text(command);
        } else {
            *self.command.borrow_mut() = Some(command.to_string());
            *self.answer_text.borrow_mut() = command.to_string();
            self.answer_label.add_css_class("vask-mono");
            self.set_answer_text(command);
        }
        let spoken = format!("Answer: {}. Enter puts it on the line.", command);
        crate::a11y::say(&self.root, &spoken, false);
        self.update_hint();
    }

    pub fn append_text(&self, piece: &str) {
        if *self.mode.borrow() != "explain" {
            return;
        }
        let markup = {
            let mut text = self.answer_text.borrow_mut();
            text.push_str(piece);
            explain_markup(&text)
        };
        self.set_explain_markup(&markup);
        let adj = self.explain_scroll.vadjustment();
        let target = (adj.upper() - adj.page_size()).max(adj.lower());
        adj.set_value(target);
    }

    pub fn set_error(&self, text: &str) {
        *self.busy.borrow_mut() = false;
        if *self.mode.borrow() == "ask" {
            *self.command.borrow_mut() = None;
            *self.answer_text.borrow_mut() = String::new();
            self.set_answer_text("");
        }
        *self.error.borrow_mut() = text.to_string();
        crate::a11y::say(&self.root, text, true);
        self.update_hint();
    }

    pub fn connect_ask<F: Fn(&str) + 'static>(&self, f: F) {
        *self.ask_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_use<F: Fn(&str) + 'static>(&self, f: F) {
        *self.use_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn submit(&self, query: &str) {
        self.entry.set_text(query);
        self.press_enter();
    }

    pub fn press_enter(&self) {
        self.handle_enter(false);
    }

    pub fn dump(&self) -> String {
        let open = *self.open.borrow();
        let mode = *self.mode.borrow();
        let busy = *self.busy.borrow();
        let query = self.entry.text().to_string();
        let command = self.command.borrow().clone().unwrap_or_default();
        let error = self.error.borrow().clone();
        let text_len = self.answer_text.borrow().len();
        format!(
            "ASK open={} mode={} busy={} query={:?} command={:?} error={:?} text_len={}",
            open, mode, busy, query, command, error, text_len
        )
    }

    fn update_title(&self) {
        let text = if *self.mode.borrow() == "explain" {
            "EXPLAIN"
        } else {
            "ASK AI"
        };
        self.title.set_text(text);
    }

    fn update_hint(&self) {
        let mode = *self.mode.borrow();
        let busy = *self.busy.borrow();
        let has_command = self.command.borrow().is_some();
        let has_text = !self.answer_text.borrow().is_empty();
        let error = self.error.borrow().clone();
        let text = hint_for(mode, busy, has_command, has_text, &error);
        self.hint.set_text(&text);
        if !error.is_empty() && (mode == "ask" || mode == "explain") {
            self.hint.remove_css_class("vask-hint");
            self.hint.add_css_class("vask-error");
        } else {
            self.hint.remove_css_class("vask-error");
            self.hint.add_css_class("vask-hint");
        }
    }

    fn on_entry_changed(&self) {
        if *self.mode.borrow() != "ask" {
            return;
        }
        let has_answer = self.command.borrow().is_some()
            || !self.answer_text.borrow().is_empty()
            || !self.error.borrow().is_empty();
        if !has_answer {
            return;
        }
        *self.command.borrow_mut() = None;
        *self.answer_text.borrow_mut() = String::new();
        *self.error.borrow_mut() = String::new();
        self.set_answer_text("");
        self.update_hint();
    }

    fn set_answer_text(&self, text: &str) {
        self.answer_label.set_text(text);
        self.answer_label.set_selectable(!text.is_empty());
    }

    fn set_explain_text(&self, text: &str) {
        self.explain_label.set_text(text);
        self.explain_label.set_selectable(!text.is_empty());
    }

    fn set_explain_markup(&self, markup: &str) {
        self.explain_label.set_markup(markup);
        self.explain_label.set_selectable(!markup.is_empty());
    }

    fn handle_enter(&self, ctrl: bool) {
        if *self.mode.borrow() != "ask" {
            return;
        }
        let cmd = self.command.borrow().clone();
        if let Some(cmd) = cmd {
            if !ctrl {
                let cb = self.use_cb.borrow().clone();
                self.close();
                if let Some(f) = cb {
                    f(&cmd);
                }
                return;
            }
        }
        let query = self.entry.text().to_string();
        *self.busy.borrow_mut() = true;
        *self.command.borrow_mut() = None;
        *self.answer_text.borrow_mut() = String::new();
        *self.error.borrow_mut() = String::new();
        self.set_answer_text("");
        self.update_hint();
        let cb = self.ask_cb.borrow().clone();
        if let Some(f) = cb {
            f(&query);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_ask_before_answer() {
        assert_eq!(hint_for("ask", false, false, false, ""), "\u{23ce} ask  \u{00b7}  esc close");
    }

    #[test]
    fn hint_ask_busy() {
        assert_eq!(hint_for("ask", true, false, false, ""), "thinking\u{2026}");
    }

    #[test]
    fn hint_ask_command() {
        assert_eq!(
            hint_for("ask", false, true, false, ""),
            "\u{23ce} put it on the line  \u{00b7}  \u{2303}\u{23ce} ask again  \u{00b7}  esc close"
        );
    }

    #[test]
    fn hint_ask_error() {
        assert_eq!(hint_for("ask", false, false, false, "boom"), "boom");
    }

    #[test]
    fn hint_explain_busy_without_text() {
        assert_eq!(
            hint_for("explain", true, false, false, ""),
            "asking the AI \u{2026} \u{00b7} esc close"
        );
    }

    #[test]
    fn hint_explain_busy_with_text() {
        assert_eq!(hint_for("explain", true, false, true, ""), "esc close");
    }

    #[test]
    fn hint_explain_error() {
        assert_eq!(
            hint_for("explain", false, false, false, "boom"),
            "boom  \u{00b7}  esc close"
        );
        assert_eq!(
            hint_for("explain", true, false, true, "boom"),
            "boom  \u{00b7}  esc close"
        );
    }

    #[test]
    fn hint_explain_finished() {
        assert_eq!(hint_for("explain", false, false, true, ""), "esc close");
        assert_eq!(hint_for("explain", false, false, false, ""), "esc close");
    }

    #[test]
    fn note_rule() {
        assert!(is_note("# missing package"));
        assert!(!is_note("ls -la"));
    }

    #[test]
    fn set_error_clears_command_and_answer() {
        if !crate::tmpbox::alone("askbar::tests::set_error_clears_command_and_answer") {
            return;
        }
        if gtk4::init().is_err() {
            return;
        }
        let bar = AskBar::new();
        bar.open_ask();
        bar.set_command("ls -l");
        assert!(bar.command.borrow().is_some());
        assert!(!bar.answer_text.borrow().is_empty());
        bar.set_error("boom");
        assert!(bar.command.borrow().is_none());
        assert!(bar.answer_text.borrow().is_empty());
        assert_eq!(bar.error.borrow().as_str(), "boom");
        assert_eq!(bar.answer_label.text().as_str(), "");
    }

    // set_error already clears stale command and answer text
    #[test]
    fn set_error_after_command_does_not_use_partial_command() {
        if !crate::tmpbox::alone("askbar::tests::set_error_after_command_does_not_use_partial_command") {
            return;
        }
        if gtk4::init().is_err() {
            return;
        }
        let bar = AskBar::new();
        let used = Rc::new(RefCell::new(Vec::<String>::new()));
        let asked = Rc::new(RefCell::new(Vec::<String>::new()));
        {
            let used_c = used.clone();
            bar.connect_use(move |c| used_c.borrow_mut().push(c.to_string()));
        }
        {
            let asked_c = asked.clone();
            bar.connect_ask(move |q| asked_c.borrow_mut().push(q.to_string()));
        }
        bar.open_ask();
        bar.set_command("ls -la");
        bar.set_error("connection reset");
        bar.press_enter();
        assert!(used.borrow().is_empty(), "use_cb must not fire on a stale command");
        assert_eq!(asked.borrow().len(), 1, "Enter must re-ask after an error");
    }
}
