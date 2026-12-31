#![allow(dead_code)]

//! Workspaces part of the Profiles page in the settings window.
//!
//! This file draws widgets and reports events. It never touches a file and
//! never calls `workspace.rs` except for the pure `clean_name` helper.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Entry, Label};
use serde_json::{json, Value};

use crate::a11y;
use crate::crash;
use crate::userkeysglue;
use crate::workspace;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Form {
    Save {
        text: String,
        problem: String,
        replace: Option<String>,
    },
    Rename {
        old: String,
        text: String,
        problem: String,
    },
}

struct Last {
    items: Vec<Item>,
    emit: Rc<dyn Fn(&str, Value)>,
}

thread_local! {
    static FORM: RefCell<Option<Form>> = RefCell::new(None);
    static FOCUS: Cell<bool> = Cell::new(false);
    static LAST: RefCell<Option<Last>> = RefCell::new(None);
}

fn typed(form: &mut Form, text: &str) {
    match form {
        Form::Save {
            text: t, replace, ..
        } => {
            *t = text.to_string();
            *replace = None;
        }
        Form::Rename { text: t, .. } => {
            *t = text.to_string();
        }
    }
}

fn with_problem(form: &Form, problem: &str) -> Form {
    match form {
        Form::Save {
            text, replace, ..
        } => Form::Save {
            text: text.clone(),
            problem: problem.to_string(),
            replace: replace.clone(),
        },
        Form::Rename { old, text, .. } => Form::Rename {
            old: old.clone(),
            text: text.clone(),
            problem: problem.to_string(),
        },
    }
}

fn form_text(form: &Form) -> &str {
    match form {
        Form::Save { text, .. } => text,
        Form::Rename { text, .. } => text,
    }
}

fn form_step(form: &Form, names: &[String]) -> Result<(String, Value), Form> {
    let text = form_text(form);
    let clean = match workspace::clean_name(text) {
        Some(c) => c,
        None => return Err(with_problem(form, "Give it a name")),
    };
    match form {
        Form::Save { replace, .. } => {
            let lower = clean.to_lowercase();
            let existing = names
                .iter()
                .find(|n| n.to_lowercase() == lower)
                .cloned();
            match existing {
                None => Ok((
                    "@ws:save".to_string(),
                    json!({"name": clean, "replace": false}),
                )),
                Some(real) => {
                    if replace.as_deref() == Some(real.as_str()) {
                        Ok((
                            "@ws:save".to_string(),
                            json!({"name": real, "replace": true}),
                        ))
                    } else {
                        Err(Form::Save {
                            text: text.to_string(),
                            problem: format!(
                                "{} is there already. Save again to replace it.",
                                real
                            ),
                            replace: Some(real),
                        })
                    }
                }
            }
        }
        Form::Rename { old, .. } => {
            if clean == *old {
                return Ok(("@prof:redraw".to_string(), Value::Null));
            }
            let lower_clean = clean.to_lowercase();
            let lower_old = old.to_lowercase();
            if lower_clean != lower_old {
                if let Some(real) = names
                    .iter()
                    .find(|n| n.to_lowercase() == lower_clean)
                {
                    return Err(Form::Rename {
                        old: old.clone(),
                        text: text.to_string(),
                        problem: format!(
                            "{} is there already. Take another name.",
                            real
                        ),
                    });
                }
            }
            Ok((
                "@ws:rename".to_string(),
                json!({"old": old, "new": clean}),
            ))
        }
    }
}

pub fn clear() {
    FORM.with(|f| {
        *f.borrow_mut() = None;
    });
    FOCUS.set(false);
}

pub fn esc() -> bool {
    let had = FORM.with(|f| {
        let mut b = f.borrow_mut();
        if b.is_some() {
            *b = None;
            true
        } else {
            false
        }
    });
    if had {
        FOCUS.set(false);
    }
    had
}

pub fn has_form() -> bool {
    FORM.with(|f| f.borrow().is_some())
}

pub fn state_line() -> String {
    FORM.with(|f| {
        let b = f.borrow();
        match b.as_ref() {
            None => "WSVIEW form=none".to_string(),
            Some(Form::Save { text, problem, .. }) => format!(
                "WSVIEW form=save text=\"{}\" problem=\"{}\"",
                text, problem
            ),
            Some(Form::Rename { text, problem, .. }) => format!(
                "WSVIEW form=rename text=\"{}\" problem=\"{}\"",
                text, problem
            ),
        }
    })
}

fn last_emit() -> Option<Rc<dyn Fn(&str, Value)>> {
    LAST.with(|l| l.borrow().as_ref().map(|last| last.emit.clone()))
}

fn last_names() -> Vec<String> {
    LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|last| last.items.iter().map(|i| i.name.clone()).collect())
            .unwrap_or_default()
    })
}

pub fn open_save() {
    FORM.with(|f| {
        *f.borrow_mut() = Some(Form::Save {
            text: String::new(),
            problem: String::new(),
            replace: None,
        });
    });
    FOCUS.set(true);
    if let Some(emit) = last_emit() {
        emit("@prof:redraw", Value::Null);
    }
}

pub fn open_rename(name: &str) -> bool {
    let found = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|last| last.items.iter().any(|i| i.name == name))
            .unwrap_or(false)
    });
    if !found {
        return false;
    }
    FORM.with(|f| {
        *f.borrow_mut() = Some(Form::Rename {
            old: name.to_string(),
            text: name.to_string(),
            problem: String::new(),
        });
    });
    FOCUS.set(true);
    if let Some(emit) = last_emit() {
        emit("@prof:redraw", Value::Null);
    }
    true
}

pub fn type_text(text: &str) -> bool {
    FORM.with(|f| {
        let mut b = f.borrow_mut();
        match b.as_mut() {
            None => false,
            Some(form) => {
                typed(form, text);
                true
            }
        }
    })
}

fn press(widget: Option<&gtk4::Widget>, emit: &Rc<dyn Fn(&str, Value)>) -> bool {
    let form = FORM.with(|f| f.borrow().clone());
    let form = match form {
        Some(f) => f,
        None => return false,
    };
    let names = last_names();
    match form_step(&form, &names) {
        Ok((event, payload)) => {
            clear();
            emit(&event, payload);
            true
        }
        Err(new_form) => {
            let problem = match &new_form {
                Form::Save { problem, .. } => problem.clone(),
                Form::Rename { problem, .. } => problem.clone(),
            };
            FORM.with(|f| {
                *f.borrow_mut() = Some(new_form);
            });
            FOCUS.set(true);
            if let Some(w) = widget {
                a11y::say(w, &problem, true);
            }
            emit("@prof:redraw", Value::Null);
            false
        }
    }
}

pub fn press_now() -> bool {
    let emit = match last_emit() {
        Some(e) => e,
        None => return false,
    };
    press(None, &emit)
}

fn query_matches(items: &[Item], query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let fixed = "workspace workspaces windows save rename delete open";
    for word in q.split_whitespace() {
        let in_fixed = fixed.contains(word);
        let in_names = items
            .iter()
            .any(|item| item.name.to_lowercase().contains(word));
        if !in_fixed && !in_names {
            return false;
        }
    }
    true
}

fn make_action_button(text: &str, accessible: &str) -> Button {
    let b = Button::new();
    b.add_css_class("vaanam-settings-choice");
    b.set_label(text);
    a11y::name(&b, accessible);
    b.set_widget_name(accessible);
    b
}

fn form_widget(
    form: &Form,
    emit: &Rc<dyn Fn(&str, Value)>,
) -> GtkBox {
    let box_ = GtkBox::new(gtk4::Orientation::Vertical, 8);
    box_.add_css_class("vaanam-prof-form");

    let entry = Entry::new();
    entry.add_css_class("vaanam-settings-text");
    entry.set_hexpand(true);
    a11y::name(&entry, "Name of the workspace");
    entry.set_text(form_text(form));
    box_.append(&entry);

    let problem = match form {
        Form::Save { problem, .. } => problem,
        Form::Rename { problem, .. } => problem,
    };
    if !problem.is_empty() {
        let warn = Label::new(Some(problem));
        warn.add_css_class("vaanam-prof-warn");
        warn.set_xalign(0.0);
        warn.set_wrap(true);
        warn.set_max_width_chars(46);
        box_.append(&warn);
    }

    let buttons = GtkBox::new(gtk4::Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);

    let (first_label, first_accessible) = match form {
        Form::Save { replace, .. } => {
            if replace.is_some() {
                ("Replace", "Save the workspace")
            } else {
                ("Save", "Save the workspace")
            }
        }
        Form::Rename { .. } => ("Rename", "Rename the workspace"),
    };
    let first_btn = make_action_button(first_label, first_accessible);
    let cancel_btn = make_action_button("Cancel", "Cancel");
    buttons.append(&first_btn);
    buttons.append(&cancel_btn);
    box_.append(&buttons);

    let emit_c = emit.clone();
    let first_c = first_btn.clone();
    first_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            press(Some(first_c.upcast_ref::<gtk4::Widget>()), &emit_c);
        });
    });

    let emit_c = emit.clone();
    cancel_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            clear();
            emit_c("@prof:redraw", Value::Null);
        });
    });

    let emit_c = emit.clone();
    let first_c = first_btn.clone();
    entry.connect_activate(move |_| {
        crash::guard("wsview", || {
            press(Some(first_c.upcast_ref::<gtk4::Widget>()), &emit_c);
        });
    });

    let first_c = first_btn.clone();
    entry.connect_changed(move |e| {
        crash::guard("wsview", || {
            let text = e.text().to_string();
            let is_save = FORM.with(|f| {
                let mut b = f.borrow_mut();
                match b.as_mut() {
                    Some(form) => {
                        typed(form, text.as_str());
                        matches!(form, Form::Save { .. })
                    }
                    None => false,
                }
            });
            if is_save {
                first_c.set_label("Save");
            }
        });
    });

    let focus_now = FOCUS.get();
    if focus_now {
        FOCUS.set(false);
        let entry_c = entry.clone();
        let select = problem.is_empty();
        gtk4::glib::idle_add_local_once(move || {
            entry_c.grab_focus();
            if select {
                entry_c.select_region(0, -1);
            } else {
                entry_c.set_position(-1);
            }
        });
    }

    box_
}

fn item_row(
    item: &Item,
    last: bool,
    ask: Option<&userkeysglue::Ask>,
    emit: &Rc<dyn Fn(&str, Value)>,
) -> GtkBox {
    let row = GtkBox::new(gtk4::Orientation::Horizontal, 12);
    row.add_css_class("vaanam-settings-row");
    if last {
        row.add_css_class("vaanam-settings-row-last");
    }
    row.set_hexpand(true);

    let left = GtkBox::new(gtk4::Orientation::Vertical, 2);
    left.set_hexpand(true);
    left.set_valign(Align::Center);

    let label = Label::new(Some(&item.name));
    label.add_css_class("vaanam-settings-label");
    label.set_xalign(0.0);
    left.append(&label);

    if !item.detail.is_empty() {
        let detail = Label::new(Some(&item.detail));
        detail.add_css_class("vaanam-settings-help");
        detail.set_xalign(0.0);
        detail.set_wrap(true);
        detail.set_max_width_chars(46);
        left.append(&detail);
    }

    let key_text = userkeysglue::keys_of(&format!("workspace:{}", item.name));
    if !key_text.is_empty() {
        let k = Label::new(Some(&key_text));
        k.add_css_class("vaanam-settings-value");
        k.set_xalign(0.0);
        left.append(&k);
    }

    row.append(&left);

    let right = GtkBox::new(gtk4::Orientation::Horizontal, 8);
    right.set_valign(Align::Center);
    right.set_halign(Align::End);

    let ask_id = format!("workspace:{}", item.name);
    if let Some(a) = ask {
        if a.id == ask_id {
            let says = Label::new(Some(&a.says));
            says.add_css_class("vaanam-keys-ask");
            says.set_xalign(1.0);
            says.set_wrap(true);
            says.set_max_width_chars(40);
            right.append(&says);
            row.append(&right);
            return row;
        }
    }

    let open_btn = make_action_button("Open", &format!("Open workspace {}", item.name));
    let emit_c = emit.clone();
    let name_c = item.name.clone();
    open_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            emit_c("@ws:open", Value::String(name_c.clone()));
        });
    });
    right.append(&open_btn);

    let key_btn = make_action_button("Key", &format!("Key for workspace {}", item.name));
    let emit_c = emit.clone();
    let id_c = ask_id.clone();
    key_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            emit_c("@key:start", Value::String(id_c.clone()));
        });
    });
    right.append(&key_btn);

    if !key_text.is_empty() {
        let off_btn = make_action_button("No key", &format!("No key for workspace {}", item.name));
        let emit_c = emit.clone();
        let id_c = ask_id.clone();
        off_btn.connect_clicked(move |_| {
            crash::guard("wsview", || {
                emit_c("@key:off", Value::String(id_c.clone()));
            });
        });
        right.append(&off_btn);
    }

    let rename_btn = make_action_button("Rename", &format!("Rename workspace {}", item.name));
    let name_c = item.name.clone();
    rename_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            open_rename(&name_c);
        });
    });
    right.append(&rename_btn);

    let del_btn = make_action_button("Delete", &format!("Delete workspace {}", item.name));
    let emit_c = emit.clone();
    let name_c = item.name.clone();
    del_btn.connect_clicked(move |_| {
        crash::guard("wsview", || {
            emit_c("@ws:delete", Value::String(name_c.clone()));
        });
    });
    right.append(&del_btn);

    row.append(&right);
    row
}

pub fn build(
    items: &[Item],
    undo: Option<String>,
    query: &str,
    emit: Rc<dyn Fn(&str, Value)>,
) -> Option<GtkBox> {
    if !query_matches(items, query) {
        return None;
    }

    LAST.with(|l| {
        *l.borrow_mut() = Some(Last {
            items: items.to_vec(),
            emit: emit.clone(),
        });
    });

    let root_box = GtkBox::new(gtk4::Orientation::Vertical, 0);

    let title = Label::new(Some("WORKSPACES"));
    title.add_css_class("vaanam-settings-group-title");
    title.set_xalign(0.0);
    a11y::role(&title, gtk4::AccessibleRole::Heading);
    root_box.append(&title);

    let help = Label::new(Some(
        "All windows with their tabs, panes and folders. Commands stand at the prompt: nothing runs until you press Enter.",
    ));
    help.add_css_class("vaanam-settings-help");
    help.add_css_class("vaanam-prof-help");
    help.set_xalign(0.0);
    help.set_wrap(true);
    help.set_max_width_chars(60);
    root_box.append(&help);

    if let Some(name) = undo {
        let row = GtkBox::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("vaanam-settings-row");
        row.add_css_class("vaanam-settings-row-last");
        row.set_hexpand(true);
        let label = Label::new(Some(&format!("{} deleted", name)));
        label.add_css_class("vaanam-settings-help");
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        let undo_btn = make_action_button(
            "Undo",
            &format!("Undo: bring back workspace {}", name),
        );
        undo_btn.set_widget_name("undo-workspace");
        let emit_c = emit.clone();
        undo_btn.connect_clicked(move |_| {
            crash::guard("wsview", || {
                emit_c("@ws:undo", Value::Null);
            });
        });
        row.append(&undo_btn);
        root_box.append(&row);
    }

    let card = GtkBox::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("vaanam-settings-card");

    let form = FORM.with(|f| f.borrow().clone());
    let asking = userkeysglue::asking();

    let mut form_placed = false;
    if items.is_empty() && form.is_none() {
        let row = GtkBox::new(gtk4::Orientation::Horizontal, 12);
        row.add_css_class("vaanam-settings-row");
        row.add_css_class("vaanam-settings-row-last");
        row.set_hexpand(true);
        let label = Label::new(Some("No workspaces yet"));
        label.add_css_class("vaanam-settings-help");
        label.set_xalign(0.0);
        row.append(&label);
        card.append(&row);
    } else {
        let last = items.len().saturating_sub(1);
        for (idx, item) in items.iter().enumerate() {
            let row = item_row(item, idx == last, asking.as_ref(), &emit);
            card.append(&row);
            if let Some(Form::Rename { old, .. }) = form.as_ref() {
                if old == &item.name {
                    if let Some(f) = form.as_ref() {
                        card.append(&form_widget(f, &emit));
                        form_placed = true;
                    }
                }
            }
        }
    }

    if !form_placed {
        if let Some(f) = form.as_ref() {
            card.append(&form_widget(f, &emit));
        }
    }

    root_box.append(&card);

    let save_all = make_action_button("Save all windows", "Save all windows as a workspace");
    save_all.set_halign(Align::Start);
    save_all.set_margin_top(8);
    save_all.connect_clicked(move |_| {
        crash::guard("wsview", || {
            open_save();
        });
    });
    root_box.append(&save_all);

    Some(root_box)
}

#[cfg(test)]
mod tests {
    use super::{form_step, typed, Form};
    use serde_json::Value;

    fn save(text: &str, replace: Option<&str>) -> Form {
        Form::Save {
            text: text.to_string(),
            problem: String::new(),
            replace: replace.map(|s| s.to_string()),
        }
    }

    fn rename(old: &str, text: &str) -> Form {
        Form::Rename {
            old: old.to_string(),
            text: text.to_string(),
            problem: String::new(),
        }
    }

    #[test]
    fn no_usable_name_gives_a_problem() {
        let names = vec!["Work".to_string()];
        let res = form_step(&save("   ", None), &names);
        match res {
            Err(Form::Save { text, problem, .. }) => {
                assert_eq!(text.as_str(), "   ");
                assert_eq!(problem.as_str(), "Give it a name");
            }
            _ => panic!("expected a problem"),
        }
    }

    #[test]
    fn save_new_name_gives_an_event() {
        let names = vec!["Work".to_string()];
        let res = form_step(&save("Play", None), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@ws:save");
                assert_eq!(payload["name"], Value::String("Play".to_string()));
                assert_eq!(payload["replace"], Value::Bool(false));
            }
            _ => panic!("expected a save"),
        }
    }

    #[test]
    fn save_existing_name_asks_again() {
        let names = vec!["Work".to_string()];
        let res = form_step(&save("work", None), &names);
        match res {
            Err(Form::Save {
                text,
                problem,
                replace,
            }) => {
                assert_eq!(text.as_str(), "work");
                assert_eq!(
                    problem.as_str(),
                    "Work is there already. Save again to replace it."
                );
                assert_eq!(replace.as_deref(), Some("Work"));
            }
            _ => panic!("expected a problem"),
        }
    }

    #[test]
    fn save_existing_name_with_replace_gives_an_event() {
        let names = vec!["Work".to_string()];
        let res = form_step(&save("work", Some("Work")), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@ws:save");
                assert_eq!(payload["name"], Value::String("Work".to_string()));
                assert_eq!(payload["replace"], Value::Bool(true));
            }
            _ => panic!("expected a save"),
        }
    }

    #[test]
    fn save_existing_name_in_another_case_uses_the_real_name() {
        let names = vec!["duo".to_string()];
        let res = form_step(&save("Duo", None), &names);
        match res {
            Err(Form::Save {
                problem, replace, ..
            }) => {
                assert_eq!(
                    problem.as_str(),
                    "duo is there already. Save again to replace it."
                );
                assert_eq!(replace.as_deref(), Some("duo"));
            }
            _ => panic!("expected a problem"),
        }
        let res = form_step(&save("Duo", Some("duo")), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@ws:save");
                assert_eq!(payload["name"], Value::String("duo".to_string()));
                assert_eq!(payload["replace"], Value::Bool(true));
            }
            _ => panic!("expected a save"),
        }
    }

    #[test]
    fn rename_same_name_does_nothing() {
        let names = vec!["Work".to_string()];
        let res = form_step(&rename("Work", "Work"), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@prof:redraw");
                assert_eq!(payload, Value::Null);
            }
            _ => panic!("expected a redraw"),
        }
    }

    #[test]
    fn rename_to_another_existing_name_gives_a_problem() {
        let names = vec!["Work".to_string(), "Play".to_string()];
        let res = form_step(&rename("Work", "play"), &names);
        match res {
            Err(Form::Rename {
                old,
                text,
                problem,
            }) => {
                assert_eq!(old.as_str(), "Work");
                assert_eq!(text.as_str(), "play");
                assert_eq!(
                    problem.as_str(),
                    "Play is there already. Take another name."
                );
            }
            _ => panic!("expected a problem"),
        }
    }

    #[test]
    fn rename_case_change_of_old_is_allowed() {
        let names = vec!["Work".to_string()];
        let res = form_step(&rename("Work", "work"), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@ws:rename");
                assert_eq!(payload["old"], Value::String("Work".to_string()));
                assert_eq!(payload["new"], Value::String("work".to_string()));
            }
            _ => panic!("expected a rename"),
        }
    }

    #[test]
    fn rename_new_name_gives_an_event() {
        let names = vec!["Work".to_string()];
        let res = form_step(&rename("Work", "Play"), &names);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@ws:rename");
                assert_eq!(payload["old"], Value::String("Work".to_string()));
                assert_eq!(payload["new"], Value::String("Play".to_string()));
            }
            _ => panic!("expected a rename"),
        }
    }

    #[test]
    fn second_press_after_typing_asks_again() {
        let names = vec!["Work".to_string()];
        let form = save("work", None);
        let first = form_step(&form, &names);
        let form = match first {
            Err(f) => f,
            _ => panic!("expected a problem"),
        };
        let mut form = form;
        typed(&mut form, "work");
        let second = form_step(&form, &names);
        match second {
            Err(Form::Save {
                problem, replace, ..
            }) => {
                assert_eq!(
                    problem.as_str(),
                    "Work is there already. Save again to replace it."
                );
                assert_eq!(replace.as_deref(), Some("Work"));
            }
            _ => panic!("expected a problem again"),
        }
    }
}
