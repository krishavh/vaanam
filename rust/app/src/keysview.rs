//! Keys page of the settings window: one row per action with its keys.
//!
//! The view keeps no state. The settings window builds it again after each change.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation};

use crate::userkeysglue;

pub const CSS: &str = ".vaanam-keys-ask { color: #ffd27a; font-weight: 600; }  .vaanam-keys-wrong { color: #ff9a8a; }";

/// Which buttons a row gets: "change", "off", "default".
fn buttons_for(id: &str, has_key: bool, mine: bool) -> Vec<&'static str> {
    if id.starts_with("own ") {
        return Vec::new();
    }
    let mut out = Vec::new();
    if id != "open-link" {
        out.push("change");
        if has_key && id != "key_prefix" {
            out.push("off");
        }
    }
    if mine {
        out.push("default");
    }
    out
}

fn keycaps_box(caps: &[Vec<String>]) -> GtkBox {
    let box_ = GtkBox::new(Orientation::Horizontal, 4);
    box_.set_valign(Align::Center);
    if caps.is_empty() {
        let none = Label::new(Some("no key"));
        none.add_css_class("vaanam-keys-or");
        box_.append(&none);
        return box_;
    }
    for (i, alt) in caps.iter().take(3).enumerate() {
        if i > 0 {
            let or = Label::new(Some("or"));
            or.add_css_class("vaanam-keys-or");
            box_.append(&or);
        }
        for key in alt {
            let cap = Label::new(Some(key));
            cap.add_css_class("vaanam-keycap");
            box_.append(&cap);
        }
    }
    box_
}

fn make_button(
    kind: &'static str,
    label: &str,
    tip: &str,
    action_label: &str,
    id: &str,
    emit: &Rc<dyn Fn(&str, &str)>,
) -> Button {
    let btn = Button::new();
    match kind {
        "default" => {
            btn.add_css_class("vaanam-settings-reset");
            btn.set_label("\u{21ba}");
        }
        _ => {
            btn.add_css_class("vaanam-settings-choice");
            btn.set_label(label);
        }
    }
    btn.set_tooltip_text(Some(tip));
    let acc = format!("{} {}", tip, action_label);
    crate::a11y::name(&btn, &acc);
    let emit_c = emit.clone();
    let id_c = id.to_string();
    let action = match kind {
        "change" => "@key:start",
        "off" => "@key:off",
        "default" => "@key:default",
        _ => "@key:start",
    };
    btn.connect_clicked(move |_| {
        crate::crash::guard("clicked", || {
            emit_c(action, &id_c);
        });
    });
    btn
}

fn build_row(
    line: &userkeysglue::Line,
    last: bool,
    ask: Option<&userkeysglue::Ask>,
    emit: &Rc<dyn Fn(&str, &str)>,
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

    let label = Label::new(Some(&line.label));
    label.add_css_class("vaanam-settings-label");
    label.set_xalign(0.0);
    left.append(&label);

    if !line.says.is_empty() {
        let says = Label::new(Some(&line.says));
        says.add_css_class("vaanam-settings-help");
        if line.wrong {
            says.add_css_class("vaanam-keys-wrong");
        }
        says.set_xalign(0.0);
        says.set_wrap(true);
        says.set_max_width_chars(46);
        left.append(&says);
    }

    row.append(&left);

    let right = GtkBox::new(Orientation::Horizontal, 8);
    right.set_valign(Align::Center);
    right.set_halign(Align::End);

    if let Some(a) = ask {
        if a.id == line.id {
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

    let has_key = !line.caps.is_empty();
    let keys = keycaps_box(&line.caps);
    if line.id == "open-link" {
        keys.set_tooltip_text(Some("Change it in config.json: a key with Click"));
    }
    right.append(&keys);

    for kind in buttons_for(&line.id, has_key, line.mine) {
        let (label, tip) = match kind {
            "change" => ("Change", "Press a new key"),
            "off" => ("Off", "No key for this"),
            "default" => ("\u{21ba}", "Back to the default"),
            _ => continue,
        };
        let btn = make_button(kind, label, tip, &line.label, &line.id, emit);
        right.append(&btn);
    }

    row.append(&right);
    row
}

pub fn build(query: &str, emit: Rc<dyn Fn(&str, &str)>) -> Option<gtk4::Box> {
    let lines = userkeysglue::lines(query);
    if lines.is_empty() {
        return None;
    }

    let root = GtkBox::new(Orientation::Vertical, 0);
    let ask = userkeysglue::asking();
    let show_intro = query.trim().is_empty();
    let any_mine = lines.iter().any(|l| l.mine);

    if show_intro {
        let intro = GtkBox::new(Orientation::Horizontal, 12);
        intro.set_hexpand(true);
        intro.set_margin_top(8);
        let help = Label::new(Some(
            "Press Change, then the new key. A key that has another use is named first.",
        ));
        help.add_css_class("vaanam-settings-help");
        help.set_xalign(0.0);
        help.set_wrap(true);
        help.set_hexpand(true);
        intro.append(&help);

        if any_mine {
            let btn = Button::new();
            btn.add_css_class("vaanam-settings-choice");
            btn.set_label("All back to default");
            btn.set_valign(Align::Center);
            crate::a11y::name(&btn, "All back to default");
            let emit_c = emit.clone();
            btn.connect_clicked(move |_| {
                crate::crash::guard("clicked", || {
                    emit_c("@key:all", "");
                });
            });
            intro.append(&btn);
        }
        root.append(&intro);
    }

    if show_intro {
        let bad = userkeysglue::homeless();
        if !bad.is_empty() {
            let title = Label::new(Some("WRONG IN CONFIG.JSON"));
            title.add_css_class("vaanam-settings-group-title");
            title.set_xalign(0.0);
            root.append(&title);

            let card = GtkBox::new(Orientation::Vertical, 0);
            card.add_css_class("vaanam-settings-card");
            let mut texts: Vec<String> = bad.iter().take(12).cloned().collect();
            if bad.len() > 12 {
                texts.push(format!("and {} more", bad.len() - 12));
            }
            let last = texts.len().saturating_sub(1);
            for (idx, text) in texts.iter().enumerate() {
                let row = GtkBox::new(Orientation::Horizontal, 12);
                row.add_css_class("vaanam-settings-row");
                if idx == last {
                    row.add_css_class("vaanam-settings-row-last");
                }
                row.set_hexpand(true);
                let label = Label::new(Some(text));
                label.add_css_class("vaanam-settings-help");
                label.add_css_class("vaanam-keys-wrong");
                label.set_xalign(0.0);
                label.set_wrap(true);
                label.set_hexpand(true);
                row.append(&label);
                card.append(&row);
            }
            root.append(&card);
        }
    }

    let mut groups: Vec<(String, Vec<userkeysglue::Line>)> = Vec::new();
    for line in lines {
        if let Some((_, list)) = groups.iter_mut().find(|(g, _)| *g == line.group) {
            list.push(line);
        } else {
            groups.push((line.group.clone(), vec![line]));
        }
    }

    for (group_name, group_lines) in groups {
        let title = Label::new(Some(&group_name.to_uppercase()));
        title.add_css_class("vaanam-settings-group-title");
        title.set_xalign(0.0);
        root.append(&title);

        let card = GtkBox::new(Orientation::Vertical, 0);
        card.add_css_class("vaanam-settings-card");
        let last = group_lines.len().saturating_sub(1);
        for (idx, line) in group_lines.iter().enumerate() {
            let row = build_row(line, idx == last, ask.as_ref(), &emit);
            card.append(&row);
        }
        root.append(&card);
    }

    Some(root)
}

#[cfg(test)]
mod tests {
    use super::buttons_for;

    #[test]
    fn own_lines_have_no_buttons() {
        assert!(buttons_for("own 1", true, true).is_empty());
    }

    #[test]
    fn open_link_only_gets_default_when_mine() {
        assert_eq!(buttons_for("open-link", true, false), Vec::<&str>::new());
        assert_eq!(buttons_for("open-link", true, true), vec!["default"]);
    }

    #[test]
    fn key_prefix_has_no_off() {
        assert_eq!(buttons_for("key_prefix", true, false), vec!["change"]);
        assert_eq!(buttons_for("key_prefix", true, true), vec!["change", "default"]);
    }

    #[test]
    fn normal_row_gets_change_off_and_default() {
        assert_eq!(
            buttons_for("zen", true, true),
            vec!["change", "off", "default"]
        );
        assert_eq!(buttons_for("zen", false, false), vec!["change"]);
    }
}
