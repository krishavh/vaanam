// appmenu.rs: a real menu bar on the Mac, made from the key table.
// Pure logic for specs/accel/dump; gio::Menu for build; install wires the action.

use gtk4::glib;
use gtk4::prelude::*;

use crate::keymap;

/// One menu: title and rows; a row is (action id, label). Empty id = separator.
pub struct MenuSpec {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

const MENUS: &[(&str, &[&str])] = &[
    (
        "Shell",
        &[
            "new-tab",
            "new-window",
            "",
            "split-right",
            "split-down",
            "",
            "ssh",
            "",
            "close-pane",
        ],
    ),
    (
        "Edit",
        &[
            "copy",
            "paste",
            "select-all",
            "",
            "find",
            "",
            "postcard",
            "grab",
            "copy-mode",
        ],
    ),
    (
        "View",
        &[
            "zoom-in",
            "zoom-out",
            "zoom-reset",
            "",
            "next-sky",
            "toggle-hud",
            "zen",
            "fullscreen",
        ],
    ),
    (
        "Go",
        &[
            "next-tab",
            "prev-tab",
            "",
            "next-pane",
            "prev-pane",
            "",
            "cmd-prev",
            "cmd-next",
            "starmap",
            "kolam-day",
            "kolam",
        ],
    ),
    ("AI", &["ask-ai", "explain", "voice", "", "broadcast"]),
    ("Focus", &["focus-start-15", "focus-break", "focus-jot"]),
    ("Help", &["palette", "shortcuts", "", "settings", "update"]),
];

/// Pure. `supported` = which action ids the window can run.
/// A row whose id is unknown in the table or not supported is left out.
/// No menu without rows, no double separators, none at the start or the end.
pub fn specs(supported: &dyn Fn(&str) -> bool) -> Vec<MenuSpec> {
    let mut out = Vec::new();
    for (title, ids) in MENUS {
        let mut rows: Vec<(&'static str, String)> = Vec::new();
        for &id in *ids {
            if id.is_empty() {
                rows.push(("", String::new()));
            } else if supported(id) {
                if let Some(sc) = keymap::get(id) {
                    rows.push((id, sc.label.clone()));
                }
            }
        }
        // Clean separators: no leading, no trailing, no doubles.
        let mut cleaned: Vec<(&'static str, String)> = Vec::new();
        for (id, label) in rows {
            if id.is_empty() {
                if cleaned.is_empty() {
                    continue;
                }
                if cleaned.last().map(|(i, _)| i.is_empty()).unwrap_or(false) {
                    continue;
                }
                cleaned.push((id, label));
            } else {
                cleaned.push((id, label));
            }
        }
        while cleaned.last().map(|(i, _)| i.is_empty()).unwrap_or(false) {
            cleaned.pop();
        }
        if !cleaned.is_empty() {
            out.push(MenuSpec {
                title,
                rows: cleaned,
            });
        }
    }
    out
}

/// "Cmd+Shift+D" -> Some("<Meta><Shift>d"), "Ctrl+Shift+T" -> Some("<Control><Shift>t"),
/// "Alt+Left" -> "<Alt>Left", "Cmd++" -> "<Meta>plus", "Cmd+/" -> "<Meta>slash",
/// "Cmd+]" -> "<Meta>bracketright", "Cmd+0" -> "<Meta>0", "F1" -> "F1",
/// "Cmd+1..9" -> None, unknown -> None.
pub fn accel(combo: &str) -> Option<String> {
    let text = combo.trim();
    if text.is_empty() {
        return None;
    }
    let mut rest = text;
    let mut mods: Vec<&str> = Vec::new();
    loop {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("ctrl+") {
            mods.push("<Control>");
            rest = &rest[5..];
        } else if lower.starts_with("shift+") {
            mods.push("<Shift>");
            rest = &rest[6..];
        } else if lower.starts_with("alt+") {
            mods.push("<Alt>");
            rest = &rest[4..];
        } else if lower.starts_with("cmd+") {
            mods.push("<Meta>");
            rest = &rest[4..];
        } else if lower.starts_with("super+") {
            mods.push("<Super>");
            rest = &rest[6..];
        } else if lower.starts_with("meta+") {
            mods.push("<Meta>");
            rest = &rest[5..];
        } else {
            break;
        }
    }
    if rest.is_empty() {
        return None;
    }
    if rest.contains("..") || rest.contains(' ') {
        return None;
    }
    let key = map_key(rest)?;
    let mut out = String::new();
    for m in mods {
        out.push_str(m);
    }
    out.push_str(&key);
    Some(out)
}

fn map_key(key: &str) -> Option<String> {
    if key.len() == 1 {
        let b = key.as_bytes()[0];
        if b.is_ascii_alphabetic() {
            return Some((b as char).to_ascii_lowercase().to_string());
        }
        if b.is_ascii_digit() {
            return Some((b as char).to_string());
        }
        return match key {
            "+" => Some("plus".to_string()),
            "/" => Some("slash".to_string()),
            "]" => Some("bracketright".to_string()),
            "[" => Some("bracketleft".to_string()),
            "\\" => Some("backslash".to_string()),
            "-" => Some("minus".to_string()),
            "=" => Some("equal".to_string()),
            "," => Some("comma".to_string()),
            "." => Some("period".to_string()),
            ";" => Some("semicolon".to_string()),
            "'" => Some("apostrophe".to_string()),
            "`" => Some("grave".to_string()),
            " " => Some("space".to_string()),
            _ => None,
        };
    }
    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "left" => Some("Left".to_string()),
        "right" => Some("Right".to_string()),
        "up" => Some("Up".to_string()),
        "down" => Some("Down".to_string()),
        "esc" | "escape" => Some("Escape".to_string()),
        "enter" | "return" => Some("Return".to_string()),
        "tab" => Some("Tab".to_string()),
        "space" => Some("space".to_string()),
        "backspace" => Some("BackSpace".to_string()),
        "delete" | "del" => Some("Delete".to_string()),
        "home" => Some("Home".to_string()),
        "end" => Some("End".to_string()),
        "pageup" | "page_up" => Some("Page_Up".to_string()),
        "pagedown" | "page_down" => Some("Page_Down".to_string()),
        "insert" => Some("Insert".to_string()),
        "plus" => Some("plus".to_string()),
        "slash" => Some("slash".to_string()),
        "bracketright" => Some("bracketright".to_string()),
        "bracketleft" => Some("bracketleft".to_string()),
        "click" => None,
        _ => {
            if lower.starts_with('f') && lower.len() >= 2 {
                if let Ok(n) = lower[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        return Some(format!("F{}", n));
                    }
                }
            }
            None
        }
    }
}

/// gio menu model; each item has the detailed action "win.run::<id>" and,
/// only for display, the attribute "accel" of the FIRST macOS key.
pub fn build(specs: &[MenuSpec], mac: bool) -> gtk4::gio::Menu {
    let _ = mac;
    let menu = gtk4::gio::Menu::new();
    for spec in specs {
        let submenu = gtk4::gio::Menu::new();
        for (id, label) in &spec.rows {
            if id.is_empty() {
                submenu.append_item(&gtk4::gio::MenuItem::new(None, None));
                continue;
            }
            let item = gtk4::gio::MenuItem::new(Some(label), None);
            let target = (*id).to_variant();
            item.set_action_and_target_value(Some("win.run"), Some(&target));
            let first = keymap::first_key(id, true);
            if let Some(a) = accel(&first) {
                item.set_attribute_value("accel", Some(&a.to_variant()));
            }
            submenu.append_item(&item);
        }
        menu.append_submenu(Some(spec.title), &submenu);
    }
    menu
}

// The window calls this on macOS; keep the symbol referenced for builds that do not.
const _: fn(
    &gtk4::Application,
    &gtk4::ApplicationWindow,
    &dyn Fn(&str) -> bool,
    bool,
    fn(&str),
) = install;

/// Adds the window action "run" (string parameter) that calls `f(id)`,
/// and sets the menubar on the application. Does nothing when `mac` is false.
pub fn install(
    app: &gtk4::Application,
    win: &gtk4::ApplicationWindow,
    supported: &dyn Fn(&str) -> bool,
    mac: bool,
    f: impl Fn(&str) + 'static,
) {
    if !mac {
        return;
    }
    let specs = specs(supported);
    let menu = build(&specs, mac);
    app.set_menubar(Some(&menu));
    let action = gtk4::gio::SimpleAction::new("run", Some(glib::VariantTy::STRING));
    action.connect_activate(move |_, param| {
 crate::crash::guard("activate", || {
        if let Some(s) = param.and_then(|v| v.get::<String>()) {
            f(&s);
        }
    });
});
    win.add_action(&action);
}

/// Build the menu again from the key table and set it on the application.
pub fn refresh(app: &gtk4::Application, supported: &dyn Fn(&str) -> bool) {
    let specs = specs(supported);
    let menu = build(&specs, true);
    app.set_menubar(Some(&menu));
}

/// One line per menu, "Shell: new-tab,new-window,-,split-right,..."
pub fn dump(specs: &[MenuSpec]) -> String {
    specs
        .iter()
        .map(|s| {
            let ids: Vec<&str> = s
                .rows
                .iter()
                .map(|(id, _)| if id.is_empty() { "-" } else { *id })
                .collect();
            format!("{}: {}", s.title, ids.join(","))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accel_table() {
        let cases: &[(&str, Option<&str>)] = &[
            ("Cmd+Shift+D", Some("<Meta><Shift>d")),
            ("Ctrl+Shift+T", Some("<Control><Shift>t")),
            ("Alt+Left", Some("<Alt>Left")),
            ("Cmd++", Some("<Meta>plus")),
            ("Cmd+/", Some("<Meta>slash")),
            ("Cmd+]", Some("<Meta>bracketright")),
            ("Cmd+0", Some("<Meta>0")),
            ("F1", Some("F1")),
            ("Cmd+1..9", None),
            ("Ctrl+PageDown", Some("<Control>Page_Down")),
            ("Ctrl+Tab", Some("<Control>Tab")),
            ("Alt+1..9", None),
            ("Ctrl+Click", None),
            ("F11", Some("F11")),
            ("Cmd+Shift+]", Some("<Meta><Shift>bracketright")),
            ("Cmd+Alt+Right", Some("<Meta><Alt>Right")),
            ("Ctrl+Cmd+F", Some("<Control><Meta>f")),
            ("Cmd+[", Some("<Meta>bracketleft")),
            ("Cmd+-", Some("<Meta>minus")),
            ("Cmd+=", Some("<Meta>equal")),
            ("Cmd+,", Some("<Meta>comma")),
            ("Cmd+.", Some("<Meta>period")),
            ("Cmd+;", Some("<Meta>semicolon")),
            ("Cmd+'", Some("<Meta>apostrophe")),
            ("Cmd+`", Some("<Meta>grave")),
            ("Cmd+\\", Some("<Meta>backslash")),
            ("Cmd+Space", Some("<Meta>space")),
            ("Cmd+Esc", Some("<Meta>Escape")),
            ("Cmd+Enter", Some("<Meta>Return")),
            ("Cmd+Backspace", Some("<Meta>BackSpace")),
            ("Cmd+Delete", Some("<Meta>Delete")),
            ("Cmd+Home", Some("<Meta>Home")),
            ("Cmd+End", Some("<Meta>End")),
            ("Cmd+PageUp", Some("<Meta>Page_Up")),
            ("Cmd+Insert", Some("<Meta>Insert")),
            ("Cmd+F12", Some("<Meta>F12")),
            ("Cmd+F13", None),
            ("Cmd+Unknown", None),
            ("", None),
            ("Cmd+", None),
            ("Ctrl+B C", None),
            ("Ctrl+B  C", None),
        ];
        for (input, expected) in cases {
            assert_eq!(
                accel(input).as_deref(),
                *expected,
                "accel({:?})",
                input
            );
        }
    }

    #[test]
    fn specs_all_supported() {
        let s = specs(&|_| true);
        assert_eq!(s.len(), 7);
        assert_eq!(s[0].title, "Shell");
        let ids: Vec<&str> = s[0].rows.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids,
            vec![
                "new-tab",
                "new-window",
                "",
                "split-right",
                "split-down",
                "",
                "ssh",
                "",
                "close-pane"
            ]
        );
        // Go menu: cmd-prev and cmd-next are in the table now; starmap is too.
        let go = s.iter().find(|m| m.title == "Go").unwrap();
        let go_ids: Vec<&str> = go.rows.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            go_ids,
            vec![
                "next-tab",
                "prev-tab",
                "",
                "next-pane",
                "prev-pane",
                "",
                "cmd-prev",
                "cmd-next",
                "starmap",
                "kolam-day",
                "kolam"
            ]
        );
    }

    #[test]
    fn specs_no_double_or_edge_separators() {
        let s = specs(&|_| true);
        for m in &s {
            assert!(!m.rows.is_empty());
            assert!(!m.rows.first().unwrap().0.is_empty());
            assert!(!m.rows.last().unwrap().0.is_empty());
            for w in m.rows.windows(2) {
                assert!(!(w[0].0.is_empty() && w[1].0.is_empty()));
            }
        }
    }

    #[test]
    fn specs_supported_filter() {
        let s = specs(&|id| id != "new-tab" && id != "copy");
        let shell = s.iter().find(|m| m.title == "Shell").unwrap();
        assert!(!shell.rows.iter().any(|(id, _)| *id == "new-tab"));
        let edit = s.iter().find(|m| m.title == "Edit").unwrap();
        assert!(!edit.rows.iter().any(|(id, _)| *id == "copy"));
    }

    #[test]
    fn dump_format() {
        let s = specs(&|_| true);
        let d = dump(&s);
        assert!(d.starts_with("Shell: new-tab,new-window,-,split-right,split-down,-,ssh,-,close-pane"));
        assert!(d.contains("\nEdit: copy,paste,select-all,-,find,-,postcard,grab"));
        assert!(d.contains("\nGo: next-tab,prev-tab,-,next-pane,prev-pane"));
    }

    #[test]
    fn build_counts() {
        let s = specs(&|_| true);
        let menu = build(&s, true);
        assert_eq!(menu.n_items(), 7);
        let shell = menu.item_link(0, "submenu").unwrap();
        assert_eq!(shell.n_items(), 9);
        let edit = menu.item_link(1, "submenu").unwrap();
        assert_eq!(edit.n_items(), 9);
        let go = menu.item_link(3, "submenu").unwrap();
        assert_eq!(go.n_items(), 11);
    }
}
