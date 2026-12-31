//! Profiles page of the settings window: profiles and colour rules.
//!
//! The page keeps no state in its widgets. The settings window builds it again
//! after each change. The only state is the thread-local EDIT form.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{
    AccessibleInvalidState, Align, Box as GtkBox, Button, DropDown, Entry, Grid, Label, Orientation,
    ScrolledWindow, TextView,
};
use serde_json::{json, Value};

use crate::a11y;
use crate::crash;
use crate::pickview;
use crate::profedit;
use crate::profiles;
use crate::schemes;
use crate::textlook;
use crate::userkeysglue;

pub const CSS: &str = ".vaanam-prof-form { padding: 14px; }  .vaanam-prof-warn { color: #ffd27a; }  .vaanam-prof-form entry:focus-within, .vaanam-prof-form scrolledwindow:focus-within { outline: 2px solid rgba(255,255,255,0.55); outline-offset: 0; }  .vaanam-prof-form textview, .vaanam-prof-form textview text { background-color: transparent; padding: 4px; }  .vaanam-prof-help { margin-bottom: 8px; }";

#[derive(Clone)]
pub struct Lists {
    pub schemes: Vec<(String, String)>,
    pub skies: Vec<(String, String)>,
}

#[derive(Clone)]
enum Edit {
    Profile {
        old: Option<String>,
        draft: profedit::Draft,
        problems: Vec<profedit::Problem>,
        focus: bool,
    },
    Rule {
        old: Option<usize>,
        draft: profedit::RuleDraft,
        problems: Vec<profedit::Problem>,
        focus: bool,
    },
}

struct Last {
    lists: Lists,
    emit: Rc<dyn Fn(&str, Value)>,
    root: serde_json::Map<String, Value>,
}

thread_local! {
    static EDIT: RefCell<Option<Edit>> = RefCell::new(None);
    static LAST: RefCell<Option<Last>> = RefCell::new(None);
}

pub fn clear() {
    EDIT.with(|e| {
        *e.borrow_mut() = None;
    });
    crate::wsview::clear();
}

pub fn esc() -> bool {
    let had = EDIT.with(|e| {
        let mut b = e.borrow_mut();
        if b.is_some() {
            *b = None;
            true
        } else {
            false
        }
    });
    let ws = crate::wsview::esc();
    had || ws
}

pub fn state_line() -> String {
    EDIT.with(|e| {
        let b = e.borrow();
        match b.as_ref() {
            None => "PROF form=none".to_string(),
            Some(Edit::Profile {
                draft, problems, ..
            }) => {
                let first = problems
                    .first()
                    .map(|p| format!("{}: {}", p.field, p.text))
                    .unwrap_or_default();
                format!(
                    "PROF form=profile name=\"{}\" problems={} first=\"{}\"",
                    draft.name,
                    problems.len(),
                    first
                )
            }
            Some(Edit::Rule {
                draft, problems, ..
            }) => {
                let first = problems
                    .first()
                    .map(|p| format!("{}: {}", p.field, p.text))
                    .unwrap_or_default();
                format!(
                    "PROF form=rule name=\"{}\" problems={} first=\"{}\"",
                    draft.pattern,
                    problems.len(),
                    first
                )
            }
        }
    })
}

pub fn test_field(field: &str, value: &str) -> bool {
    EDIT.with(|e| {
        let mut b = e.borrow_mut();
        match b.as_mut() {
            None => false,
            Some(Edit::Profile { draft, .. }) => match field {
                "name" => {
                    draft.name = value.to_string();
                    true
                }
                "program" => {
                    draft.program = value.to_string();
                    true
                }
                "folder" => {
                    draft.folder = value.to_string();
                    true
                }
                "colours" => {
                    draft.colours = value.to_string();
                    true
                }
                "sky" => {
                    draft.sky = value.to_string();
                    true
                }
                "font_size" => {
                    draft.font_size = value.to_string();
                    true
                }
                "env" => {
                    draft.env = value.to_string();
                    true
                }
                _ => false,
            },
            Some(Edit::Rule { draft, .. }) => match field {
                "pattern" => {
                    draft.pattern = value.to_string();
                    true
                }
                "colours" => {
                    draft.colours = value.to_string();
                    true
                }
                "kind" => {
                    if value == "host" {
                        draft.on_host = true;
                        true
                    } else if value == "folder" {
                        draft.on_host = false;
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            },
        }
    })
}

fn query_matches(root: &serde_json::Map<String, Value>, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let fixed = [
        "profiles",
        "profile",
        "colour rules",
        "color rules",
        "ssh host",
        "folder",
    ];
    if fixed.iter().any(|s| s.contains(&q)) {
        return true;
    }
    profedit::names(root)
        .iter()
        .any(|name| name.to_lowercase().contains(&q))
}

fn set_invalid<W: IsA<gtk4::Widget> + IsA<gtk4::Accessible>>(w: &W, problem: Option<&profedit::Problem>, base: &str) {
    let dd = w.upcast_ref::<gtk4::Widget>().downcast_ref::<DropDown>();
    if problem.is_none() && dd.is_some() {
        w.update_state(&[gtk4::accessible::State::Invalid(
            AccessibleInvalidState::False,
        )]);
        return;
    }
    let text = match problem {
        Some(p) => format!("{}. {}", base, p.text),
        None => base.to_string(),
    };
    if problem.is_some() {
        w.update_state(&[gtk4::accessible::State::Invalid(
            AccessibleInvalidState::True,
        )]);
    } else {
        w.update_state(&[gtk4::accessible::State::Invalid(
            AccessibleInvalidState::False,
        )]);
    }
    a11y::name(w, &text);
    if let Some(dd) = dd {
        if let Some(child) = dd.first_child() {
            a11y::name(&child, &text);
        }
    }
}

fn problem_for<'a>(problems: &'a [profedit::Problem], field: &str) -> Option<&'a profedit::Problem> {
    problems.iter().find(|p| p.field == field)
}

fn field_label(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class("vaanam-settings-label");
    l.set_xalign(0.0);
    l
}

fn problem_label(problem: Option<&profedit::Problem>) -> Label {
    let l = Label::new(None);
    l.add_css_class("vaanam-keys-wrong");
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_max_width_chars(46);
    if let Some(p) = problem {
        l.set_text(&p.text);
    }
    l
}

fn make_choice_button(text: &str, active: bool) -> Button {
    let b = Button::new();
    b.add_css_class("vaanam-settings-choice");
    if active {
        b.add_css_class("vaanam-settings-choice-active");
    }
    b.set_label(text);
    b
}

fn make_action_button(text: &str, accessible: &str) -> Button {
    let b = Button::new();
    b.add_css_class("vaanam-settings-choice");
    b.set_label(text);
    a11y::name(&b, accessible);
    b.set_widget_name(accessible);
    b
}

fn preview_markup_from_scheme(s: &schemes::Scheme) -> String {
    let mut colours: Vec<[u8; 3]> = Vec::with_capacity(8);
    colours.push(s.bg);
    colours.push(s.fg);
    for i in 1..=6 {
        colours.push(s.palette[i]);
    }
    let squares = pickview::sample_markup(&colours);
    let bg = schemes::hex(s.bg);
    let fg = schemes::hex(s.fg);
    let blue = schemes::hex(s.palette[4]);
    let red = schemes::hex(s.palette[1]);
    format!(
        "{} <span background=\"{}\"><span foreground=\"{}\">ls</span>  <span foreground=\"{}\">main.rs</span>  <span foreground=\"{}\">error</span></span>",
        squares, bg, fg, blue, red
    )
}

pub fn preview_markup(id: &str) -> String {
    if id.is_empty() {
        return String::new();
    }
    let own = textlook::own_schemes();
    match schemes::find(id, own.as_slice()) {
        Some(s) => preview_markup_from_scheme(s),
        None => String::new(),
    }
}

fn scheme_choice_parts(
    current: &str,
    first: &str,
    list: &[(String, String)],
    label: &str,
    on_pick: Rc<dyn Fn(&str)>,
) -> (GtkBox, DropDown) {
    let mut ids: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    ids.push(String::new());
    names.push(first.to_string());
    for (id, name) in list {
        ids.push(id.clone());
        names.push(name.clone());
    }
    if !current.is_empty() && !ids.iter().any(|id| id == current) {
        ids.push(current.to_string());
        names.push(format!("{} (not found)", current));
    }
    let name_refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let dropdown = DropDown::from_strings(&name_refs);
    dropdown.set_enable_search(true);
    dropdown.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(),
        None::<gtk4::Expression>,
        "string",
    )));
    a11y::drop_name(&dropdown, label);
    let sel = ids.iter().position(|id| id == current).unwrap_or(0);
    dropdown.set_selected(sel as u32);

    let preview = Label::new(None);
    preview.set_xalign(0.0);
    preview.set_markup(&preview_markup(current));
    a11y::silent(&preview);

    let ids_c = ids.clone();
    let preview_c = preview.clone();
    let on_pick_c = on_pick.clone();
    dropdown.connect_selected_notify(move |dd| {
        crash::guard("prof", || {
            let idx = dd.selected() as usize;
            if let Some(id) = ids_c.get(idx) {
                preview_c.set_markup(&preview_markup(id));
                on_pick_c(id);
            }
        });
    });

    let box_ = GtkBox::new(Orientation::Vertical, 4);
    box_.append(&dropdown);
    box_.append(&preview);
    (box_, dropdown)
}

pub fn scheme_choice(
    current: &str,
    first: &str,
    list: &[(String, String)],
    label: &str,
    on_pick: Rc<dyn Fn(&str)>,
) -> GtkBox {
    scheme_choice_parts(current, first, list, label, on_pick).0
}

fn sky_choice(
    current: &str,
    first: &str,
    list: &[(String, String)],
    label: &str,
    on_pick: Rc<dyn Fn(&str)>,
) -> DropDown {
    let mut ids: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    ids.push(String::new());
    names.push(first.to_string());
    for (id, name) in list {
        ids.push(id.clone());
        names.push(name.clone());
    }
    if !current.is_empty() && !ids.iter().any(|id| id == current) {
        ids.push(current.to_string());
        names.push(format!("{} (not found)", current));
    }
    let name_refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
    let dropdown = DropDown::from_strings(&name_refs);
    dropdown.set_enable_search(true);
    dropdown.set_expression(Some(gtk4::PropertyExpression::new(
        gtk4::StringObject::static_type(),
        None::<gtk4::Expression>,
        "string",
    )));
    a11y::drop_name(&dropdown, label);
    let sel = ids.iter().position(|id| id == current).unwrap_or(0);
    dropdown.set_selected(sel as u32);

    let ids_c = ids.clone();
    let on_pick_c = on_pick.clone();
    dropdown.connect_selected_notify(move |dd| {
        crash::guard("prof", || {
            let idx = dd.selected() as usize;
            if let Some(id) = ids_c.get(idx) {
                on_pick_c(id);
            }
        });
    });

    dropdown
}

fn profile_row(
    name: &str,
    summary: &str,
    key_text: &str,
    last: bool,
    ask: Option<&userkeysglue::Ask>,
    emit: &Rc<dyn Fn(&str, Value)>,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("vaanam-settings-row");
    if last {
        row.add_css_class("vaanam-settings-row-last");
    }
    row.set_hexpand(true);

    let left = GtkBox::new(Orientation::Vertical, 2);
    left.set_hexpand(true);
    left.set_valign(Align::Center);

    let label = Label::new(Some(name));
    label.add_css_class("vaanam-settings-label");
    label.set_xalign(0.0);
    left.append(&label);

    if !summary.is_empty() {
        let s = Label::new(Some(summary));
        s.add_css_class("vaanam-settings-help");
        s.set_xalign(0.0);
        s.set_wrap(true);
        s.set_max_width_chars(46);
        left.append(&s);
    }

    if !key_text.is_empty() {
        let k = Label::new(Some(key_text));
        k.add_css_class("vaanam-settings-value");
        k.set_xalign(0.0);
        left.append(&k);
    }

    row.append(&left);

    let right = GtkBox::new(Orientation::Horizontal, 8);
    right.set_valign(Align::Center);
    right.set_halign(Align::End);

    let ask_id = format!("profile:{}", name);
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

    let key_btn = make_action_button("Key", &format!("Key for profile {}", name));
    let emit_c = emit.clone();
    let id_c = ask_id.clone();
    key_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            emit_c("@key:start", Value::String(id_c.clone()));
        });
    });
    right.append(&key_btn);

    if !key_text.is_empty() {
        let off_btn = make_action_button("No key", &format!("No key for profile {}", name));
        let emit_c = emit.clone();
        let id_c = ask_id.clone();
        off_btn.connect_clicked(move |_| {
            crash::guard("prof", || {
                emit_c("@key:off", Value::String(id_c.clone()));
            });
        });
        right.append(&off_btn);
    }

    let change_btn = make_action_button("Change", &format!("Change profile {}", name));
    let name_c = name.to_string();
    change_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            open_profile(Some(&name_c));
        });
    });
    right.append(&change_btn);

    let copy_btn = make_action_button("Copy", &format!("Copy profile {}", name));
    let name_c = name.to_string();
    copy_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            open_copy(&name_c);
        });
    });
    right.append(&copy_btn);

    let del_btn = make_action_button("Delete", &format!("Delete profile {}", name));
    let emit_c = emit.clone();
    let name_c = name.to_string();
    del_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            emit_c("@prof:delete", Value::String(name_c.clone()));
        });
    });
    right.append(&del_btn);

    row.append(&right);
    row
}

fn rule_row(
    index: usize,
    rule: &profedit::RuleDraft,
    first: bool,
    last: bool,
    emit: &Rc<dyn Fn(&str, Value)>,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("vaanam-settings-row");
    if last {
        row.add_css_class("vaanam-settings-row-last");
    }
    row.set_hexpand(true);

    let left = GtkBox::new(Orientation::Vertical, 2);
    left.set_hexpand(true);
    left.set_valign(Align::Center);

    let title = if rule.on_host {
        format!("ssh {}", rule.pattern)
    } else {
        format!("folder {}", rule.pattern)
    };
    let label = Label::new(Some(&title));
    label.add_css_class("vaanam-settings-label");
    label.set_xalign(0.0);
    left.append(&label);

    let colours = GtkBox::new(Orientation::Horizontal, 8);
    colours.set_valign(Align::Center);
    let preview = Label::new(None);
    preview.set_markup(&preview_markup(&rule.colours));
    colours.append(&preview);
    let scheme_name = {
        let own = textlook::own_schemes();
        schemes::find(&rule.colours, own.as_slice())
            .map(|s| s.name.clone())
            .unwrap_or_else(|| rule.colours.clone())
    };
    let scheme_label = Label::new(Some(&scheme_name));
    scheme_label.add_css_class("vaanam-settings-help");
    scheme_label.set_xalign(0.0);
    colours.append(&scheme_label);
    left.append(&colours);

    row.append(&left);

    let right = GtkBox::new(Orientation::Horizontal, 8);
    right.set_valign(Align::Center);
    right.set_halign(Align::End);

    if !first {
        let up_btn = make_action_button("Up", &format!("Move rule {} up", title));
        let emit_c = emit.clone();
        up_btn.connect_clicked(move |_| {
            crash::guard("prof", || {
                emit_c("@rule:up", json!(index));
            });
        });
        right.append(&up_btn);
    }

    let change_btn = make_action_button("Change", &format!("Change rule {}", title));
    change_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            open_rule(Some(index));
        });
    });
    right.append(&change_btn);

    let del_btn = make_action_button("Delete", &format!("Delete the rule {}", title));
    let emit_c = emit.clone();
    del_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            emit_c("@rule:delete", json!(index));
        });
    });
    right.append(&del_btn);

    row.append(&right);
    row
}

fn build_profile_form(
    draft: profedit::Draft,
    problems: Vec<profedit::Problem>,
    focus: bool,
    lists: &Lists,
    emit: &Rc<dyn Fn(&str, Value)>,
    root_map: &serde_json::Map<String, Value>,
) -> GtkBox {
    let form = GtkBox::new(Orientation::Vertical, 8);
    form.add_css_class("vaanam-prof-form");

    let grid = Grid::new();
    grid.set_column_spacing(12);
    grid.set_row_spacing(8);
    grid.set_hexpand(true);

    let mut row = 0i32;

    let name_label = field_label("Name");
    grid.attach(&name_label, 0, row, 1, 1);
    let name_entry = Entry::new();
    name_entry.add_css_class("vaanam-settings-text");
    name_entry.set_text(&draft.name);
    name_entry.set_hexpand(true);
    let name_problem = problem_for(&problems, "name");
    set_invalid(&name_entry, name_problem, "Name");
    let name_box = GtkBox::new(Orientation::Vertical, 2);
    name_box.append(&name_entry);
    if let Some(p) = name_problem {
        name_box.append(&problem_label(Some(p)));
    }
    grid.attach(&name_box, 1, row, 1, 1);
    row += 1;

    let program_label = field_label("Program");
    grid.attach(&program_label, 0, row, 1, 1);
    let program_entry = Entry::new();
    program_entry.add_css_class("vaanam-settings-text");
    program_entry.set_placeholder_text(Some("your shell"));
    program_entry.set_text(&draft.program);
    program_entry.set_hexpand(true);
    let program_problem = problem_for(&problems, "program");
    set_invalid(&program_entry, program_problem, "Program");
    let program_box = GtkBox::new(Orientation::Vertical, 2);
    program_box.append(&program_entry);
    if let Some(p) = program_problem {
        program_box.append(&problem_label(Some(p)));
    }
    grid.attach(&program_box, 1, row, 1, 1);
    row += 1;

    let folder_label = field_label("Folder");
    grid.attach(&folder_label, 0, row, 1, 1);
    let folder_entry = Entry::new();
    folder_entry.add_css_class("vaanam-settings-text");
    folder_entry.set_placeholder_text(Some("~/work"));
    folder_entry.set_text(&draft.folder);
    folder_entry.set_hexpand(true);
    let folder_problem = problem_for(&problems, "folder");
    set_invalid(&folder_entry, folder_problem, "Folder");
    let folder_box = GtkBox::new(Orientation::Vertical, 2);
    folder_box.append(&folder_entry);
    if let Some(p) = folder_problem {
        folder_box.append(&problem_label(Some(p)));
    }
    grid.attach(&folder_box, 1, row, 1, 1);
    row += 1;

    let colours_label = field_label("Colours");
    grid.attach(&colours_label, 0, row, 1, 1);
    let colours_problem = problem_for(&problems, "colours");
    let (colours_choice, colours_dd) = scheme_choice_parts(
        &draft.colours,
        "None",
        &lists.schemes,
        "Colours",
        Rc::new(|id| {
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.colours = id.to_string();
                }
            });
        }),
    );
    set_invalid(&colours_dd, colours_problem, "Colours");
    let colours_box = GtkBox::new(Orientation::Vertical, 2);
    colours_box.append(&colours_choice);
    if let Some(p) = colours_problem {
        colours_box.append(&problem_label(Some(p)));
    }
    grid.attach(&colours_box, 1, row, 1, 1);
    row += 1;

    let sky_label = field_label("Sky");
    grid.attach(&sky_label, 0, row, 1, 1);
    let sky_problem = problem_for(&problems, "sky");
    let sky_dd = sky_choice(
        &draft.sky,
        "None",
        &lists.skies,
        "Sky",
        Rc::new(|id| {
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.sky = id.to_string();
                }
            });
        }),
    );
    set_invalid(&sky_dd, sky_problem, "Sky");
    let sky_box = GtkBox::new(Orientation::Vertical, 2);
    sky_box.append(&sky_dd);
    if let Some(p) = sky_problem {
        sky_box.append(&problem_label(Some(p)));
    }
    grid.attach(&sky_box, 1, row, 1, 1);
    row += 1;

    let size_label = field_label("Text size");
    grid.attach(&size_label, 0, row, 1, 1);
    let size_entry = Entry::new();
    size_entry.add_css_class("vaanam-settings-text");
    size_entry.set_placeholder_text(Some("14"));
    size_entry.set_text(&draft.font_size);
    size_entry.set_hexpand(true);
    let size_problem = problem_for(&problems, "font_size");
    set_invalid(&size_entry, size_problem, "Text size");
    let size_box = GtkBox::new(Orientation::Vertical, 2);
    size_box.append(&size_entry);
    if let Some(p) = size_problem {
        size_box.append(&problem_label(Some(p)));
    }
    grid.attach(&size_box, 1, row, 1, 1);
    row += 1;

    let env_label = field_label("Variables");
    grid.attach(&env_label, 0, row, 1, 1);
    let env_view = TextView::new();
    env_view.set_monospace(true);
    env_view.set_accepts_tab(false);
    env_view.set_wrap_mode(gtk4::WrapMode::WordChar);
    let env_buffer = env_view.buffer();
    env_buffer.set_text(&draft.env);
    let env_scroll = ScrolledWindow::new();
    env_scroll.add_css_class("vaanam-settings-text");
    env_scroll.set_min_content_height(72);
    env_scroll.set_max_content_height(144);
    env_scroll.set_hexpand(true);
    env_scroll.set_has_frame(false);
    env_scroll.set_child(Some(&env_view));
    let env_problem = problem_for(&problems, "env");
    set_invalid(&env_view, env_problem, "Variables");
    let env_warn = Label::new(None);
    env_warn.add_css_class("vaanam-prof-warn");
    env_warn.set_xalign(0.0);
    env_warn.set_wrap(true);
    env_warn.set_max_width_chars(46);
    let env_box = GtkBox::new(Orientation::Vertical, 2);
    env_box.append(&env_scroll);
    if let Some(p) = env_problem {
        env_box.append(&problem_label(Some(p)));
    }
    env_box.append(&env_warn);
    grid.attach(&env_box, 1, row, 1, 1);

    form.append(&grid);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    let save_btn = make_action_button("Save", "Save the profile");
    let cancel_btn = make_action_button("Cancel", "Cancel");
    buttons.append(&save_btn);
    buttons.append(&cancel_btn);
    form.append(&buttons);

    let update_warn = {
        let warn = env_warn.clone();
        move |text: &str| {
            let secrets = profedit::secrets(text);
            if secrets.is_empty() {
                warn.set_text("");
            } else {
                let names = secrets.join(", ");
                warn.set_text(&format!(
                    "{} looks like a secret. config.json is plain text: everybody who can read your files can read it. Better: let the shell read it from a password store.",
                    names
                ));
            }
        }
    };
    update_warn(&draft.env);

    let update_warn_c = update_warn.clone();
    name_entry.connect_changed(move |e| {
        crash::guard("prof", || {
            let text = e.text().to_string();
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.name = text;
                }
            });
        });
    });
    program_entry.connect_changed(move |e| {
        crash::guard("prof", || {
            let text = e.text().to_string();
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.program = text;
                }
            });
        });
    });
    folder_entry.connect_changed(move |e| {
        crash::guard("prof", || {
            let text = e.text().to_string();
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.folder = text;
                }
            });
        });
    });
    size_entry.connect_changed(move |e| {
        crash::guard("prof", || {
            let text = e.text().to_string();
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.font_size = text;
                }
            });
        });
    });
    env_buffer.connect_changed(move |buf| {
        crash::guard("prof", || {
            let start = buf.start_iter();
            let end = buf.end_iter();
            let text = buf.text(&start, &end, false).to_string();
            update_warn_c(&text);
            EDIT.with(|ed| {
                if let Some(Edit::Profile { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.env = text;
                }
            });
        });
    });

    let save_emit = emit.clone();
    let save_lists = Lists {
        schemes: lists.schemes.clone(),
        skies: lists.skies.clone(),
    };
    let save_root = root_map.clone();
    let save_btn_c = save_btn.clone();
    save_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            press_save(
                Some(save_btn_c.upcast_ref::<gtk4::Widget>()),
                &save_lists,
                &save_emit,
                &save_root,
            );
        });
    });

    let cancel_emit = emit.clone();
    cancel_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            clear();
            cancel_emit("@prof:redraw", Value::Null);
        });
    });

    let activate_emit = emit.clone();
    let activate_lists = Lists {
        schemes: lists.schemes.clone(),
        skies: lists.skies.clone(),
    };
    let activate_root = root_map.clone();
    let activate_btn = save_btn.clone();
    let activate_name = name_entry.clone();
    let activate_program = program_entry.clone();
    let activate_folder = folder_entry.clone();
    let activate_size = size_entry.clone();
    let activate = move || {
        press_save(
            Some(activate_btn.upcast_ref::<gtk4::Widget>()),
            &activate_lists,
            &activate_emit,
            &activate_root,
        );
    };
    let activate = Rc::new(activate);
    for entry in [&activate_name, &activate_program, &activate_folder, &activate_size] {
        let a = activate.clone();
        entry.connect_activate(move |_| {
            crash::guard("prof", || {
                a();
            });
        });
    }

    if focus {
        let target = focus_target_profile(&problems, &name_entry, &program_entry, &folder_entry, &colours_dd, &sky_dd, &size_entry, &env_view);
        gtk4::glib::idle_add_local_once(move || {
            target.grab_focus();
            if let Ok(entry) = target.downcast::<Entry>() {
                entry.select_region(0, -1);
            }
        });
    }

    form
}

fn build_rule_form(
    draft: profedit::RuleDraft,
    problems: Vec<profedit::Problem>,
    focus: bool,
    lists: &Lists,
    emit: &Rc<dyn Fn(&str, Value)>,
    root_map: &serde_json::Map<String, Value>,
) -> GtkBox {
    let form = GtkBox::new(Orientation::Vertical, 8);
    form.add_css_class("vaanam-prof-form");

    let kind_box = GtkBox::new(Orientation::Horizontal, 8);
    let host_btn = make_choice_button("SSH host", draft.on_host);
    let folder_btn = make_choice_button("Folder", !draft.on_host);
    a11y::pressed(&host_btn, draft.on_host);
    a11y::pressed(&folder_btn, !draft.on_host);
    kind_box.append(&host_btn);
    kind_box.append(&folder_btn);
    form.append(&kind_box);

    let grid = Grid::new();
    grid.set_column_spacing(12);
    grid.set_row_spacing(8);
    grid.set_hexpand(true);

    let pattern_label = field_label("Pattern");
    grid.attach(&pattern_label, 0, 0, 1, 1);
    let pattern_entry = Entry::new();
    pattern_entry.add_css_class("vaanam-settings-text");
    pattern_entry.set_text(&draft.pattern);
    pattern_entry.set_hexpand(true);
    let pattern_problem = problem_for(&problems, "pattern");
    set_invalid(&pattern_entry, pattern_problem, "Pattern");
    let pattern_box = GtkBox::new(Orientation::Vertical, 2);
    pattern_box.append(&pattern_entry);
    if let Some(p) = pattern_problem {
        pattern_box.append(&problem_label(Some(p)));
    }
    grid.attach(&pattern_box, 1, 0, 1, 1);

    let colours_label = field_label("Colours");
    grid.attach(&colours_label, 0, 1, 1, 1);
    let colours_problem = problem_for(&problems, "colours");
    let (colours_choice, colours_dd) = scheme_choice_parts(
        &draft.colours,
        "None",
        &lists.schemes,
        "Colours",
        Rc::new(|id| {
            EDIT.with(|ed| {
                if let Some(Edit::Rule { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.colours = id.to_string();
                }
            });
        }),
    );
    set_invalid(&colours_dd, colours_problem, "Colours");
    let colours_box = GtkBox::new(Orientation::Vertical, 2);
    colours_box.append(&colours_choice);
    if let Some(p) = colours_problem {
        colours_box.append(&problem_label(Some(p)));
    }
    grid.attach(&colours_box, 1, 1, 1, 1);

    form.append(&grid);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    let save_btn = make_action_button("Save", "Save the rule");
    let cancel_btn = make_action_button("Cancel", "Cancel");
    buttons.append(&save_btn);
    buttons.append(&cancel_btn);
    form.append(&buttons);

    let host_btn_c = host_btn.clone();
    let folder_btn_c = folder_btn.clone();
    host_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            host_btn_c.add_css_class("vaanam-settings-choice-active");
            folder_btn_c.remove_css_class("vaanam-settings-choice-active");
            a11y::pressed(&host_btn_c, true);
            a11y::pressed(&folder_btn_c, false);
            EDIT.with(|ed| {
                if let Some(Edit::Rule { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.on_host = true;
                }
            });
        });
    });
    let host_btn_c = host_btn.clone();
    let folder_btn_c = folder_btn.clone();
    folder_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            folder_btn_c.add_css_class("vaanam-settings-choice-active");
            host_btn_c.remove_css_class("vaanam-settings-choice-active");
            a11y::pressed(&folder_btn_c, true);
            a11y::pressed(&host_btn_c, false);
            EDIT.with(|ed| {
                if let Some(Edit::Rule { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.on_host = false;
                }
            });
        });
    });

    pattern_entry.connect_changed(move |e| {
        crash::guard("prof", || {
            let text = e.text().to_string();
            EDIT.with(|ed| {
                if let Some(Edit::Rule { draft, .. }) = ed.borrow_mut().as_mut() {
                    draft.pattern = text;
                }
            });
        });
    });

    let save_emit = emit.clone();
    let save_lists = Lists {
        schemes: lists.schemes.clone(),
        skies: lists.skies.clone(),
    };
    let save_root = root_map.clone();
    let save_btn_c = save_btn.clone();
    save_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            press_save(
                Some(save_btn_c.upcast_ref::<gtk4::Widget>()),
                &save_lists,
                &save_emit,
                &save_root,
            );
        });
    });

    let cancel_emit = emit.clone();
    cancel_btn.connect_clicked(move |_| {
        crash::guard("prof", || {
            clear();
            cancel_emit("@prof:redraw", Value::Null);
        });
    });

    let activate_emit = emit.clone();
    let activate_lists = Lists {
        schemes: lists.schemes.clone(),
        skies: lists.skies.clone(),
    };
    let activate_root = root_map.clone();
    let activate_btn = save_btn.clone();
    let activate_pattern = pattern_entry.clone();
    let activate = move || {
        press_save(
            Some(activate_btn.upcast_ref::<gtk4::Widget>()),
            &activate_lists,
            &activate_emit,
            &activate_root,
        );
    };
    let activate = Rc::new(activate);
    let a = activate.clone();
    activate_pattern.connect_activate(move |_| {
        crash::guard("prof", || {
            a();
        });
    });

    if focus {
        let target = focus_target_rule(&problems, &pattern_entry, &colours_dd);
        gtk4::glib::idle_add_local_once(move || {
            target.grab_focus();
            if let Ok(entry) = target.downcast::<Entry>() {
                entry.select_region(0, -1);
            }
        });
    }

    form
}

pub fn build(
    root: &Value,
    query: &str,
    lists: &Lists,
    back: Option<String>,
    emit: Rc<dyn Fn(&str, Value)>,
) -> Option<GtkBox> {
    let root_map = root.as_object().cloned().unwrap_or_default();
    if !query_matches(&root_map, query) {
        return None;
    }

    let root_box = GtkBox::new(Orientation::Vertical, 0);

    if let Some(words) = back {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.add_css_class("vaanam-settings-row");
        row.add_css_class("vaanam-settings-row-last");
        row.set_hexpand(true);
        let label = Label::new(Some(&words));
        label.add_css_class("vaanam-settings-help");
        label.set_xalign(0.0);
        label.set_hexpand(true);
        row.append(&label);
        let undo = make_action_button("Undo", "Undo");
        undo.set_widget_name("undo-profile");
        let emit_c = emit.clone();
        undo.connect_clicked(move |_| {
            crash::guard("prof", || {
                emit_c("@prof:back", Value::Null);
            });
        });
        row.append(&undo);
        root_box.append(&row);
    }

    LAST.with(|l| {
        *l.borrow_mut() = Some(Last {
            lists: lists.clone(),
            emit: emit.clone(),
            root: root_map.clone(),
        });
    });

    let edit = EDIT.with(|e| e.borrow().clone());
    let asking = userkeysglue::asking();
    let parsed_profiles = profiles::parse_profiles(root.get("profiles"));
    let names = profedit::names(&root_map);
    let rules = profedit::rules(&root_map);

    let profiles_title = Label::new(Some("PROFILES"));
    profiles_title.add_css_class("vaanam-settings-group-title");
    profiles_title.set_xalign(0.0);
    a11y::role(&profiles_title, gtk4::AccessibleRole::Heading);
    root_box.append(&profiles_title);

    let profiles_help = Label::new(Some(
        "A named start: a program, a folder, colours, a sky, a text size and variables.",
    ));
    profiles_help.add_css_class("vaanam-settings-help");
    profiles_help.add_css_class("vaanam-prof-help");
    profiles_help.set_xalign(0.0);
    profiles_help.set_wrap(true);
    profiles_help.set_max_width_chars(60);
    root_box.append(&profiles_help);

    let profiles_card = GtkBox::new(Orientation::Vertical, 0);
    profiles_card.add_css_class("vaanam-settings-card");

    let mut profile_form: Option<GtkBox> = None;
    let mut profile_form_old: Option<String> = None;
    if let Some(Edit::Profile {
        old,
        draft,
        problems,
        focus,
    }) = edit.as_ref()
    {
        profile_form_old = old.clone();
        profile_form = Some(build_profile_form(
            draft.clone(),
            problems.clone(),
            *focus,
            lists,
            &emit,
            &root_map,
        ));
    }

    if names.is_empty() && profile_form.is_none() {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.add_css_class("vaanam-settings-row");
        row.add_css_class("vaanam-settings-row-last");
        row.set_hexpand(true);
        let label = Label::new(Some("No profiles yet"));
        label.add_css_class("vaanam-settings-help");
        label.set_xalign(0.0);
        row.append(&label);
        profiles_card.append(&row);
    } else {
        let last = names.len().saturating_sub(1);
        for (idx, name) in names.iter().enumerate() {
            let summary = profiles::find(&parsed_profiles, name)
                .map(profiles::summary)
                .unwrap_or_default();
            let key_text = userkeysglue::keys_of(&format!("profile:{}", name));
            let row = profile_row(
                name,
                &summary,
                &key_text,
                idx == last,
                asking.as_ref(),
                &emit,
            );
            profiles_card.append(&row);
            if profile_form_old.as_deref() == Some(name.as_str()) {
                if let Some(form) = profile_form.take() {
                    profiles_card.append(&form);
                }
            }
        }
    }

    if let Some(form) = profile_form {
        profiles_card.append(&form);
    }

    root_box.append(&profiles_card);

    let add_profile = make_action_button("Add a profile", "Add a profile");
    add_profile.connect_clicked(move |_| {
        crash::guard("prof", || {
            open_profile(None);
        });
    });
    let from_tab = make_action_button("From this tab", "New profile from the tab in front");
    let emit_c = emit.clone();
    from_tab.connect_clicked(move |_| {
        crash::guard("prof", || {
            emit_c("@prof:from-tab", Value::Null);
        });
    });
    let profile_buttons = GtkBox::new(Orientation::Horizontal, 8);
    profile_buttons.set_halign(Align::Start);
    profile_buttons.set_margin_top(8);
    profile_buttons.append(&add_profile);
    profile_buttons.append(&from_tab);
    root_box.append(&profile_buttons);

    let rules_title = Label::new(Some("COLOUR RULES"));
    rules_title.add_css_class("vaanam-settings-group-title");
    rules_title.set_xalign(0.0);
    a11y::role(&rules_title, gtk4::AccessibleRole::Heading);
    root_box.append(&rules_title);

    let rules_help = Label::new(Some(
        "Other colours for an ssh host or a folder. The first rule that fits wins.",
    ));
    rules_help.add_css_class("vaanam-settings-help");
    rules_help.add_css_class("vaanam-prof-help");
    rules_help.set_xalign(0.0);
    rules_help.set_wrap(true);
    rules_help.set_max_width_chars(60);
    root_box.append(&rules_help);

    let rules_card = GtkBox::new(Orientation::Vertical, 0);
    rules_card.add_css_class("vaanam-settings-card");

    let mut rule_form: Option<GtkBox> = None;
    let mut rule_form_old: Option<usize> = None;
    if let Some(Edit::Rule {
        old,
        draft,
        problems,
        focus,
    }) = edit.as_ref()
    {
        rule_form_old = *old;
        rule_form = Some(build_rule_form(
            draft.clone(),
            problems.clone(),
            *focus,
            lists,
            &emit,
            &root_map,
        ));
    }

    if rules.is_empty() && rule_form.is_none() {
        let row = GtkBox::new(Orientation::Horizontal, 12);
        row.add_css_class("vaanam-settings-row");
        row.add_css_class("vaanam-settings-row-last");
        row.set_hexpand(true);
        let label = Label::new(Some("No colour rules yet"));
        label.add_css_class("vaanam-settings-help");
        label.set_xalign(0.0);
        row.append(&label);
        rules_card.append(&row);
    } else {
        let last = rules.len().saturating_sub(1);
        for (idx, (index, rule)) in rules.iter().enumerate() {
            let row = rule_row(*index, rule, idx == 0, idx == last, &emit);
            rules_card.append(&row);
            if rule_form_old == Some(*index) {
                if let Some(form) = rule_form.take() {
                    rules_card.append(&form);
                }
            }
        }
    }

    if let Some(form) = rule_form {
        rules_card.append(&form);
    }

    root_box.append(&rules_card);

    let add_rule = make_action_button("Add a rule", "Add a rule");
    add_rule.connect_clicked(move |_| {
        crash::guard("prof", || {
            open_rule(None);
        });
    });
    let for_place = make_action_button("For this place", "New rule for the place in front");
    let emit_c = emit.clone();
    for_place.connect_clicked(move |_| {
        crash::guard("prof", || {
            emit_c("@rule:from-tab", Value::Null);
        });
    });
    let rule_buttons = GtkBox::new(Orientation::Horizontal, 8);
    rule_buttons.set_halign(Align::Start);
    rule_buttons.set_margin_top(8);
    rule_buttons.append(&add_rule);
    rule_buttons.append(&for_place);
    root_box.append(&rule_buttons);

    EDIT.with(|e| {
        if let Some(edit) = e.borrow_mut().as_mut() {
            match edit {
                Edit::Profile { focus, .. } => *focus = false,
                Edit::Rule { focus, .. } => *focus = false,
            }
        }
    });

    Some(root_box)
}

fn save_step(
    edit: &Edit,
    root: &serde_json::Map<String, Value>,
    schemes: &[String],
    skies: &[String],
) -> Result<(String, Value), Vec<profedit::Problem>> {
    match edit {
        Edit::Profile { old, draft, .. } => {
            let problems = profedit::check(root, draft, old.as_deref(), schemes, skies);
            if !problems.is_empty() {
                return Err(problems);
            }
            let payload = json!({
                "old": old,
                "draft": {
                    "name": draft.name,
                    "program": draft.program,
                    "folder": draft.folder,
                    "colours": draft.colours,
                    "sky": draft.sky,
                    "font_size": draft.font_size,
                    "env": draft.env,
                }
            });
            Ok(("@prof:save".to_string(), payload))
        }
        Edit::Rule { old, draft, .. } => {
            let problems = profedit::check_rule(root, draft, *old, schemes);
            if !problems.is_empty() {
                return Err(problems);
            }
            let payload = json!({
                "index": old,
                "draft": {
                    "on_host": draft.on_host,
                    "pattern": draft.pattern,
                    "colours": draft.colours,
                }
            });
            Ok(("@rule:save".to_string(), payload))
        }
    }
}

fn press_save(
    w: Option<&gtk4::Widget>,
    lists: &Lists,
    emit: &Rc<dyn Fn(&str, Value)>,
    root: &serde_json::Map<String, Value>,
) -> bool {
    let edit = EDIT.with(|e| e.borrow().clone());
    let edit = match edit {
        Some(e) => e,
        None => return false,
    };
    let schemes: Vec<String> = lists.schemes.iter().map(|(id, _)| id.clone()).collect();
    let skies: Vec<String> = lists.skies.iter().map(|(id, _)| id.clone()).collect();
    match save_step(&edit, root, &schemes, &skies) {
        Ok((event, payload)) => {
            clear();
            emit(&event, payload);
            true
        }
        Err(problems) => {
            EDIT.with(|e| {
                let mut b = e.borrow_mut();
                if let Some(edit) = b.as_mut() {
                    match edit {
                        Edit::Profile {
                            problems: p,
                            focus,
                            ..
                        } => {
                            *p = problems.clone();
                            *focus = true;
                        }
                        Edit::Rule {
                            problems: p,
                            focus,
                            ..
                        } => {
                            *p = problems.clone();
                            *focus = true;
                        }
                    }
                }
            });
            emit("@prof:redraw", Value::Null);
            if let Some(widget) = w {
                if let Some(first) = problems.first() {
                    a11y::say(widget, &first.text, true);
                }
            }
            false
        }
    }
}

fn focus_target_profile(
    problems: &[profedit::Problem],
    name: &Entry,
    program: &Entry,
    folder: &Entry,
    colours: &DropDown,
    sky: &DropDown,
    size: &Entry,
    env: &TextView,
) -> gtk4::Widget {
    let fields: [(&str, &gtk4::Widget); 7] = [
        ("name", name.upcast_ref()),
        ("program", program.upcast_ref()),
        ("folder", folder.upcast_ref()),
        ("colours", colours.upcast_ref()),
        ("sky", sky.upcast_ref()),
        ("font_size", size.upcast_ref()),
        ("env", env.upcast_ref()),
    ];
    for (field, widget) in fields {
        if problems.iter().any(|p| p.field == field) {
            return widget.clone();
        }
    }
    name.upcast_ref::<gtk4::Widget>().clone()
}

fn focus_target_rule(
    problems: &[profedit::Problem],
    pattern: &Entry,
    colours: &DropDown,
) -> gtk4::Widget {
    let fields: [(&str, &gtk4::Widget); 2] = [
        ("pattern", pattern.upcast_ref()),
        ("colours", colours.upcast_ref()),
    ];
    for (field, widget) in fields {
        if problems.iter().any(|p| p.field == field) {
            return widget.clone();
        }
    }
    pattern.upcast_ref::<gtk4::Widget>().clone()
}

/// True when a form is open (saved or not).
pub fn has_form() -> bool {
    EDIT.with(|e| e.borrow().is_some())
}

pub fn press_save_now() -> bool {
    let last = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|last| (last.lists.clone(), last.emit.clone(), last.root.clone()))
    });
    let (lists, emit, root) = match last {
        Some(v) => v,
        None => return false,
    };
    press_save(None, &lists, &emit, &root)
}

pub fn press_cancel_now() {
    clear();
    let emit = LAST.with(|l| l.borrow().as_ref().map(|last| last.emit.clone()));
    if let Some(emit) = emit {
        emit("@prof:redraw", Value::Null);
    }
}

pub fn open_profile(old: Option<&str>) -> bool {
    let last = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|last| (last.root.clone(), last.emit.clone()))
    });
    let (root, emit) = match last {
        Some(v) => v,
        None => return false,
    };
    let draft = match old {
        Some(name) => match profedit::draft_of(&root, name) {
            Some(d) => d,
            None => return false,
        },
        None => profedit::Draft {
            name: profedit::free_name(&root, "Profile"),
            ..Default::default()
        },
    };
    EDIT.with(|e| {
        *e.borrow_mut() = Some(Edit::Profile {
            old: old.map(|s| s.to_string()),
            draft,
            problems: Vec::new(),
            focus: true,
        });
    });
    emit("@prof:redraw", Value::Null);
    true
}

pub fn open_draft(draft: profedit::Draft) -> bool {
    let emit = LAST.with(|l| l.borrow().as_ref().map(|last| last.emit.clone()));
    let emit = match emit {
        Some(e) => e,
        None => return false,
    };
    EDIT.with(|e| {
        *e.borrow_mut() = Some(Edit::Profile {
            old: None,
            draft,
            problems: Vec::new(),
            focus: true,
        });
    });
    emit("@prof:redraw", Value::Null);
    true
}

pub fn open_rule_draft(draft: profedit::RuleDraft) -> bool {
    let emit = LAST.with(|l| l.borrow().as_ref().map(|last| last.emit.clone()));
    let emit = match emit {
        Some(e) => e,
        None => return false,
    };
    EDIT.with(|e| {
        *e.borrow_mut() = Some(Edit::Rule {
            old: None,
            draft,
            problems: Vec::new(),
            focus: true,
        });
    });
    emit("@prof:redraw", Value::Null);
    true
}

pub fn open_copy(name: &str) -> bool {
    let root = LAST.with(|l| l.borrow().as_ref().map(|last| last.root.clone()));
    let root = match root {
        Some(r) => r,
        None => return false,
    };
    let mut draft = match profedit::draft_of(&root, name) {
        Some(d) => d,
        None => return false,
    };
    draft.name = profedit::free_name(&root, name);
    open_draft(draft)
}

pub fn draft_line() -> String {
    EDIT.with(|e| {
        let b = e.borrow();
        match b.as_ref() {
            None => "PROFDRAFT none".to_string(),
            Some(Edit::Profile { draft, .. }) => format!(
                "PROFDRAFT name=\"{}\" program=\"{}\" folder=\"{}\" colours=\"{}\" sky=\"{}\" font_size=\"{}\"",
                draft.name, draft.program, draft.folder, draft.colours, draft.sky, draft.font_size
            ),
            Some(Edit::Rule { draft, .. }) => format!(
                "RULEDRAFT host={} pattern=\"{}\" colours=\"{}\"",
                draft.on_host, draft.pattern, draft.colours
            ),
        }
    })
}

pub fn open_rule(old: Option<usize>) -> bool {
    let last = LAST.with(|l| {
        l.borrow()
            .as_ref()
            .map(|last| (last.root.clone(), last.emit.clone()))
    });
    let (root, emit) = match last {
        Some(v) => v,
        None => return false,
    };
    let draft = match old {
        Some(index) => {
            let rules = profedit::rules(&root);
            match rules.iter().find(|(i, _)| *i == index) {
                Some((_, r)) => r.clone(),
                None => return false,
            }
        }
        None => profedit::RuleDraft {
            on_host: true,
            pattern: String::new(),
            colours: String::new(),
        },
    };
    EDIT.with(|e| {
        *e.borrow_mut() = Some(Edit::Rule {
            old,
            draft,
            problems: Vec::new(),
            focus: true,
        });
    });
    emit("@prof:redraw", Value::Null);
    true
}

#[cfg(test)]
mod tests {
    use super::{preview_markup, query_matches, save_step, Edit};
    use crate::profedit;
    use serde_json::{json, Value};

    #[test]
    fn query_matches_fixed_words_and_profile_names() {
        let root = json!({"profiles": {"Work": {}}});
        let map = root.as_object().cloned().unwrap_or_default();
        assert!(query_matches(&map, "prof"));
        assert!(query_matches(&map, "colour"));
        assert!(query_matches(&map, "work"));
        assert!(!query_matches(&map, "zzz"));
    }

    #[test]
    fn preview_markup_of_nord_has_a_colour() {
        let m = preview_markup("nord");
        assert!(m.contains('#'));
    }

    #[test]
    fn preview_markup_of_unknown_is_empty() {
        assert!(preview_markup("no-such-scheme").is_empty());
        assert!(preview_markup("").is_empty());
    }

    #[test]
    fn save_step_reports_a_problem_for_a_wrong_draft() {
        let root = json!({"profiles": {}});
        let map = root.as_object().cloned().unwrap_or_default();
        let edit = Edit::Profile {
            old: None,
            draft: profedit::Draft {
                name: String::new(),
                ..Default::default()
            },
            problems: Vec::new(),
            focus: false,
        };
        let schemes: Vec<String> = Vec::new();
        let skies: Vec<String> = Vec::new();
        let res = save_step(&edit, &map, &schemes, &skies);
        match res {
            Err(problems) => assert!(!problems.is_empty()),
            Ok(_) => panic!("expected a problem"),
        }
    }

    #[test]
    fn save_step_gives_a_profile_event_with_colours_and_sky() {
        let root = json!({"profiles": {}});
        let map = root.as_object().cloned().unwrap_or_default();
        let edit = Edit::Profile {
            old: None,
            draft: profedit::Draft {
                name: "Work".to_string(),
                program: String::new(),
                folder: String::new(),
                colours: "nord".to_string(),
                sky: "dawn".to_string(),
                font_size: String::new(),
                env: String::new(),
            },
            problems: Vec::new(),
            focus: false,
        };
        let schemes: Vec<String> = vec!["nord".to_string()];
        let skies: Vec<String> = vec!["dawn".to_string()];
        let res = save_step(&edit, &map, &schemes, &skies);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@prof:save");
                assert_eq!(payload["draft"]["colours"], Value::String("nord".to_string()));
                assert_eq!(payload["draft"]["sky"], Value::String("dawn".to_string()));
            }
            Err(_) => panic!("expected a save"),
        }
    }

    #[test]
    fn save_step_gives_a_rule_event() {
        let root = json!({"colour_rules": []});
        let map = root.as_object().cloned().unwrap_or_default();
        let edit = Edit::Rule {
            old: None,
            draft: profedit::RuleDraft {
                on_host: true,
                pattern: "example.com".to_string(),
                colours: "nord".to_string(),
            },
            problems: Vec::new(),
            focus: false,
        };
        let schemes: Vec<String> = vec!["nord".to_string()];
        let skies: Vec<String> = Vec::new();
        let res = save_step(&edit, &map, &schemes, &skies);
        match res {
            Ok((event, payload)) => {
                assert_eq!(event.as_str(), "@rule:save");
                assert_eq!(payload["draft"]["pattern"], Value::String("example.com".to_string()));
                assert_eq!(payload["draft"]["colours"], Value::String("nord".to_string()));
            }
            Err(_) => panic!("expected a save"),
        }
    }
}
