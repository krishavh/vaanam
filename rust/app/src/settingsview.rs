//! Settings panel: the table from `crate::settings` drawn over the sky (GTK 4).
//!
//! The view never writes a file. It reports each change with `connect_change`
//! and the window decides what to do with it.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DropDown, Entry, FlowBox, Label, Orientation, Overlay, Scale,
    ScrolledWindow, Switch,
};

use crate::settings::{self, Item, Kind, Page};

#[allow(dead_code)] // settings view: wired into the window in the next step
type ChangeCb = Rc<RefCell<Option<Rc<dyn Fn(&str, serde_json::Value)>>>>;
#[allow(dead_code)] // settings view: wired into the window in the next step
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

const PANEL_MAX_W: i32 = 980;
const PANEL_MAX_H: i32 = 680;
const LEFT_W: i32 = 200;
const SKY_CARD_W: i32 = 176;
const SKY_CARD_H: i32 = 100;
const SLIDER_W: i32 = 220;
const TEXT_W: i32 = 260;
const SLIDER_THROTTLE_MS: u64 = 150;

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

fn page_title(page: Page) -> &'static str {
    settings::pages()
        .iter()
        .find(|(p, _, _)| *p == page)
        .map(|(_, title, _)| *title)
        .unwrap_or("Settings")
}

fn page_from_name(name: &str) -> Option<Page> {
    let q = name.trim();
    if q.is_empty() {
        return None;
    }
    for (p, title, sign) in settings::pages() {
        if title.eq_ignore_ascii_case(q) || sign.eq_ignore_ascii_case(q) {
            return Some(*p);
        }
    }
    None
}

fn items_for_page(page: Page) -> Vec<&'static Item> {
    settings::items()
        .iter()
        .filter(|i| i.page == page)
        .collect()
}

fn items_for_query(query: &str) -> Vec<&'static Item> {
    settings::search(query)
}

fn visible_items(page: Page, query: &str) -> Vec<&'static Item> {
    if query.trim().is_empty() {
        items_for_page(page)
    } else {
        items_for_query(query)
    }
}

fn group_items<'a>(items: &[&'a Item]) -> Vec<(&'static str, Vec<&'a Item>)> {
    let mut groups: Vec<(&'static str, Vec<&'a Item>)> = Vec::new();
    for item in items {
        if let Some((_, list)) = groups.iter_mut().find(|(g, _)| *g == item.group) {
            list.push(*item);
        } else {
            groups.push((item.group, vec![*item]));
        }
    }
    groups
}

fn card_columns(width: i32) -> usize {
    if width >= 740 {
        4
    } else if width >= 550 {
        3
    } else {
        2
    }
}

fn state_line_parts(
    open: bool,
    page: &str,
    rows: usize,
    query: &str,
    sky: &str,
) -> String {
    format!(
        "SETTINGS open={} page={} rows={} query=\"{}\" sky={}",
        open, page, rows, query, sky
    )
}

fn sky_theme_name(root: &serde_json::Value) -> String {
    settings::shown(root, "theme")
        .as_str()
        .unwrap_or("sky")
        .to_string()
}

fn slider_text(item: &Item, value: &serde_json::Value) -> String {
    if item.key == "dim" && value.is_null() {
        return "auto".to_string();
    }
    match value.as_f64() {
        Some(n) => settings::value_text(item, n),
        None => String::new(),
    }
}

fn is_default(root: &serde_json::Value, key: &str) -> bool {
    let def = match settings::default_of(key) {
        Some(v) => v,
        None => return false,
    };
    settings::shown(root, key) == def
}

fn hex_to_rgb(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim().trim_start_matches('#');
    let parse = |s: &str| u8::from_str_radix(s, 16).unwrap_or(255);
    match h.len() {
        6 => (
            parse(&h[0..2]),
            parse(&h[2..4]),
            parse(&h[4..6]),
        ),
        3 => {
            let r = parse(&h[0..1]);
            let g = parse(&h[1..2]);
            let b = parse(&h[2..3]);
            (r.saturating_mul(17), g.saturating_mul(17), b.saturating_mul(17))
        }
        _ => (255, 255, 255),
    }
}

fn accent_rgba(hex: &str, alpha: f32) -> String {
    let (r, g, b) = hex_to_rgb(hex);
    format!("rgba({},{},{},{:.2})", r, g, b, alpha)
}

fn rgb_hex(rgb: [f32; 3]) -> String {
    let c = |v: f32| -> u8 {
        let x = v.clamp(0.0, 1.0);
        (x * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", c(rgb[0]), c(rgb[1]), c(rgb[2]))
}

fn sky_colors(name: &str) -> (String, String) {
    let t = crate::themes::get(name);
    (rgb_hex(t.c1), rgb_hex(t.c2))
}

fn escape_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn font_preview_markup(font: &str) -> String {
    let text = "The quick brown fox  0O 1lI  => != {}[]  \u{276f}";
    format!(
        "<span font_family=\"{}\">{}</span>",
        escape_markup(font),
        escape_markup(text)
    )
}

fn normalize_value(
    root: &serde_json::Value,
    key: &str,
    value: serde_json::Value,
) -> Option<serde_json::Value> {
    let mut tmp = root.clone();
    settings::set(&mut tmp, key, value).ok()?;
    Some(settings::shown(&tmp, key))
}

fn item_by_key(key: &str) -> Option<&'static Item> {
    settings::items().iter().find(|i| i.key == key)
}

fn stops(root: &gtk4::Widget) -> Vec<gtk4::Widget> {
    let mut out = Vec::new();
    collect_stops(root, &mut out);
    out
}

fn collect_stops(w: &gtk4::Widget, out: &mut Vec<gtk4::Widget>) {
    if w.is_focusable() && w.is_visible() && w.is_sensitive() {
        out.push(w.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        collect_stops(&c, out);
        child = c.next_sibling();
    }
}

fn is_our_name(w: &gtk4::Widget) -> bool {
    let name = w.widget_name();
    let type_name = w.type_().name();
    name != type_name
}

/// The widget with the keyboard, when it is inside `area`.
fn keyboard_in(area: &GtkBox) -> Option<gtk4::Widget> {
    let f = area.root().and_then(|r| gtk4::prelude::RootExt::focus(&r))?;
    if f.is_ancestor(area) { Some(f) } else { None }
}

fn landing(
    names: &[String],
    want: Option<&str>,
    own: bool,
    undo: Option<&str>,
    old: usize,
) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    if let Some(u) = undo {
        if let Some(i) = names.iter().position(|n| n == u) {
            return Some(i);
        }
    }
    if let Some(w) = want {
        if names.get(old).map(|n| n.as_str()) == Some(w) {
            return Some(old);
        }
        if own {
            if let Some(i) = names.iter().position(|n| n == w) {
                return Some(i);
            }
        }
    }
    None
}

/// The family part of a font description: a trailing number after a space is a size.
fn font_family(font: &str) -> &str {
    let t = font.trim();
    if let Some(pos) = t.rfind(' ') {
        let tail = &t[pos + 1..];
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
            return t[..pos].trim_end();
        }
    }
    t
}

/// The list for the font dropdown and the index of the current family.
/// An empty value means the default font. A family that is not in the list goes in front.
fn font_choice(fonts: &[String], current: &str, default: &str) -> (Vec<String>, usize) {
    let raw = if current.trim().is_empty() { default } else { current };
    let family = font_family(raw);
    if let Some(idx) = fonts.iter().position(|f| f == family) {
        return (fonts.to_vec(), idx);
    }
    let lower = family.to_lowercase();
    if let Some(idx) = fonts.iter().position(|f| f.to_lowercase() == lower) {
        return (fonts.to_vec(), idx);
    }
    let mut list = Vec::with_capacity(fonts.len() + 1);
    list.push(family.to_string());
    list.extend(fonts.iter().cloned());
    (list, 0)
}

// ---------------------------------------------------------------------------
// Control handles
// ---------------------------------------------------------------------------

#[allow(dead_code)] // settings view: wired into the window in the next step
enum Control {
    Switch {
        widget: Switch,
    },
    Slider {
        scale: Scale,
        value_label: Label,
        item: &'static Item,
    },
    Choice {
        buttons: Vec<(String, Button)>,
    },
    Text {
        entry: Entry,
    },
    Font {
        dropdown: DropDown,
        preview: Label,
        fonts: Vec<String>,
    },
    Sky {
        buttons: Vec<(String, Button)>,
    },
    Scheme,
}

// ---------------------------------------------------------------------------
// SettingsView
// ---------------------------------------------------------------------------

#[allow(dead_code)] // settings view: wired into the window in the next step
pub struct SettingsView {
    root: GtkBox,
    left: GtkBox,
    right_scroll: ScrolledWindow,
    right_box: GtkBox,
    search: Entry,
    page_buttons: RefCell<Vec<(Page, Button)>>,
    controls: RefCell<HashMap<String, Control>>,
    root_value: RefCell<serde_json::Value>,
    skies: RefCell<Vec<(String, String)>>,
    lists: RefCell<crate::profview::Lists>,
    back: RefCell<Option<String>>,
    fonts: RefCell<Vec<String>>,
    page: Cell<Page>,
    query: RefCell<String>,
    open: Cell<bool>,
    suppress: Cell<bool>,
    accent: RefCell<String>,
    css: gtk4::CssProvider,
    change_cb: ChangeCb,
    closed_cb: ClosedCb,
    win_w: Cell<i32>,
    win_h: Cell<i32>,
    weak: RefCell<Weak<SettingsView>>,
    slider_timers: RefCell<HashMap<String, glib::SourceId>>,
    slider_last: RefCell<HashMap<String, Instant>>,
    slider_pending: RefCell<HashMap<String, f64>>,
    undo: Cell<Option<&'static str>>,
    landing: RefCell<Option<(Option<String>, bool, usize)>>,
}

#[allow(dead_code)] // settings view: wired into the window in the next step
impl SettingsView {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Horizontal, 0);
        root.add_css_class("vaanam-settings");
        root.set_halign(Align::Center);
        root.set_valign(Align::Center);
        root.set_visible(false);
        root.set_size_request(PANEL_MAX_W, PANEL_MAX_H);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "Settings");

        let left = GtkBox::new(Orientation::Vertical, 0);
        left.add_css_class("vaanam-settings-left");
        left.set_size_request(LEFT_W, -1);
        // The search field expands inside; the column itself keeps its width.
        left.set_hexpand(false);
        left.set_valign(Align::Fill);

        let title = Label::new(Some("Settings"));
        title.add_css_class("vaanam-settings-title");
        title.set_xalign(0.0);
        left.append(&title);

        let search = Entry::new();
        search.add_css_class("vaanam-settings-search");
        search.set_placeholder_text(Some("Search"));
        search.set_hexpand(true);
        crate::a11y::name(&search, "Search settings");
        left.append(&search);

        let pages_box = GtkBox::new(Orientation::Vertical, 2);
        pages_box.set_vexpand(true);
        left.append(&pages_box);

        let config_btn = Button::new();
        config_btn.add_css_class("vaanam-settings-config");
        config_btn.set_label("config.json");
        config_btn.set_halign(Align::Start);
        crate::a11y::name(&config_btn, "Open config.json");
        left.append(&config_btn);

        let right_scroll = ScrolledWindow::new();
        right_scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
        right_scroll.set_overlay_scrolling(true);
        right_scroll.set_hexpand(true);
        right_scroll.set_vexpand(true);

        let right_box = GtkBox::new(Orientation::Vertical, 0);
        right_box.add_css_class("vaanam-settings-right");
        right_box.set_hexpand(true);
        right_box.set_vexpand(true);
        right_scroll.set_child(Some(&right_box));

        root.append(&left);
        root.append(&right_scroll);

        let css = gtk4::CssProvider::new();
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let view = Rc::new_cyclic(|weak: &Weak<SettingsView>| SettingsView {
            root,
            left,
            right_scroll,
            right_box,
            search,
            page_buttons: RefCell::new(Vec::new()),
            controls: RefCell::new(HashMap::new()),
            root_value: RefCell::new(serde_json::json!({})),
            skies: RefCell::new(Vec::new()),
            lists: RefCell::new(crate::profview::Lists {
                schemes: Vec::new(),
                skies: Vec::new(),
            }),
            back: RefCell::new(None),
            fonts: RefCell::new(Vec::new()),
            page: Cell::new(Page::Look),
            query: RefCell::new(String::new()),
            open: Cell::new(false),
            suppress: Cell::new(false),
            accent: RefCell::new("#7fe0c0".to_string()),
            css,
            change_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
            win_w: Cell::new(1320),
            win_h: Cell::new(820),
            weak: RefCell::new(weak.clone()),
            slider_timers: RefCell::new(HashMap::new()),
            slider_last: RefCell::new(HashMap::new()),
            slider_pending: RefCell::new(HashMap::new()),
            undo: Cell::new(None),
            landing: RefCell::new(None),
        });

        view.apply_css();
        view.build_page_buttons(&pages_box);
        view.wire_search();
        view.wire_config_button(&config_btn);

        view
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn set_lists(&self, schemes: Vec<(String, String)>) {
        self.lists.borrow_mut().schemes = schemes;
    }

    pub fn set_back(&self, back: Option<String>) {
        *self.back.borrow_mut() = back;
    }

    pub fn back_words(&self) -> Option<String> {
        self.back.borrow().clone()
    }

    pub fn open(
        self: &Rc<Self>,
        root: serde_json::Value,
        skies: Vec<(String, String)>,
        fonts: Vec<String>,
        win_w: i32,
        win_h: i32,
    ) {
        self.win_w.set(win_w);
        self.win_h.set(win_h);
        *self.root_value.borrow_mut() = root;
        *self.skies.borrow_mut() = skies.clone();
        self.lists.borrow_mut().skies = skies;
        *self.fonts.borrow_mut() = fonts;
        self.page.set(Page::Look);
        *self.query.borrow_mut() = String::new();
        self.open.set(true);
        *self.back.borrow_mut() = None;
        crate::profview::clear();

        let w = PANEL_MAX_W.min((win_w - 80).max(320));
        let h = PANEL_MAX_H.min((win_h - 80).max(240));
        self.root.set_size_request(w, h);
        self.root.set_visible(true);

        self.suppress.set(true);
        self.search.set_text("");
        self.suppress.set(false);

        self.update_page_buttons();
        self.rebuild_right();
        self.to_top();
        self.search.grab_focus();
    }

    pub fn close(&self) {
        crate::userkeysglue::settings_closed();
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        *self.back.borrow_mut() = None;
        self.root.set_visible(false);
        self.cancel_slider_timers();
        crate::profview::clear();
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn set_accent(&self, hex: &str) {
        *self.accent.borrow_mut() = hex.to_string();
        self.apply_css();
    }

    pub fn connect_change<F: Fn(&str, serde_json::Value) + 'static>(&self, f: F) {
        *self.change_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    /// The file changed on disk. The same content changes nothing, so a slider in use stays.
    pub fn refresh(&self, root: serde_json::Value) {
        if *self.root_value.borrow() == root {
            return;
        }
        *self.root_value.borrow_mut() = root;
        self.suppress.set(true);
        self.rebuild_right();
        self.suppress.set(false);
    }

    pub fn key(&self, name: &str) -> bool {
        match name {
            "Esc" => {
                if crate::profview::esc() {
                    self.rebuild();
                    return true;
                }
                crate::userkeysglue::settings_closed();
                if !self.query.borrow().is_empty() {
                    self.set_query("");
                } else {
                    self.close();
                }
                true
            }
            _ => false,
        }
    }

    fn to_top(&self) {
        self.right_scroll.vadjustment().set_value(0.0);
        let weak = self.weak.borrow().clone();
        crate::timers::timeout_add_local_once(Duration::from_millis(15), move || {
            if let Some(view) = weak.upgrade() {
                view.right_scroll.vadjustment().set_value(0.0);
            }
        });
    }

    fn go(&self, page: Page) {
        crate::userkeysglue::settings_closed();
        crate::profview::clear();
        self.page.set(page);
        *self.query.borrow_mut() = String::new();
        self.suppress.set(true);
        self.search.set_text("");
        self.suppress.set(false);
        self.update_page_buttons();
        self.rebuild_right();
        self.to_top();
    }

    pub fn show_page(&self, name: &str) -> bool {
        let page = match page_from_name(name) {
            Some(p) => p,
            None => return false,
        };
        self.go(page);
        true
    }

    pub fn set_query(&self, q: &str) {
        crate::userkeysglue::settings_closed();
        crate::profview::clear();
        *self.query.borrow_mut() = q.to_string();
        self.suppress.set(true);
        self.search.set_text(q);
        self.suppress.set(false);
        self.rebuild_right();
        self.to_top();
    }

    pub fn set_value(&self, key: &str, v: serde_json::Value) -> bool {
        let item = match item_by_key(key) {
            Some(i) => i,
            None => return false,
        };
        let root = self.root_value.borrow().clone();
        let norm = match normalize_value(&root, key, v) {
            Some(x) => x,
            None => return false,
        };
        self.suppress.set(true);
        self.apply_control_value(item, &norm);
        self.suppress.set(false);
        self.emit_change(key, norm);
        true
    }

    pub fn state_line(&self) -> String {
        let root = self.root_value.borrow().clone();
        let page = page_title(self.page.get());
        let query = self.query.borrow().clone();
        let rows = visible_items(self.page.get(), &query).len();
        let sky = sky_theme_name(&root);
        let scroll = self.right_scroll.vadjustment().value().round() as i64;
        format!(
            "{} scroll={}",
            state_line_parts(self.open.get(), page, rows, &query, &sky),
            scroll
        )
    }

    pub fn scroll_end(&self) {
        let adj = self.right_scroll.vadjustment();
        let end = (adj.upper() - adj.page_size()).max(0.0);
        adj.set_value(end);
    }

    pub fn click_page(&self, name: &str) -> bool {
        let page = match page_from_name(name) {
            Some(p) => p,
            None => return false,
        };
        let btn = self
            .page_buttons
            .borrow()
            .iter()
            .find(|(p, _)| *p == page)
            .map(|(_, b)| b.clone());
        match btn {
            Some(b) => {
                b.emit_clicked();
                true
            }
            None => false,
        }
    }

    /// Build the right side again and keep the scroll position.
    pub fn rebuild(&self) {
        if !self.open.get() {
            return;
        }
        let scroll = self.right_scroll.vadjustment().value();
        self.suppress.set(true);
        self.rebuild_right();
        self.suppress.set(false);
        let weak = self.weak.borrow().clone();
        crate::timers::timeout_add_local_once(Duration::from_millis(10), move || {
            if let Some(view) = weak.upgrade() {
                view.right_scroll.vadjustment().set_value(scroll);
            }
        });
    }

    // -----------------------------------------------------------------------
    // CSS
    // -----------------------------------------------------------------------

    fn apply_css(&self) {
        let accent = self.accent.borrow().clone();
        let soft = accent_rgba(&accent, 0.14);
        let softer = accent_rgba(&accent, 0.08);
        let css = format!(
            ".vaanam-settings {{ background-image: none; background-color: rgba(11,14,24,0.985); border: 1px solid rgba(255,255,255,0.14); border-radius: 20px; box-shadow: 0 18px 60px rgba(0,0,0,0.60), 0 0 0 4000px rgba(3,5,10,0.52); }}\n\
             .vaanam-settings-left {{ background-image: none; background-color: rgba(255,255,255,0.03); border-right: 1px solid rgba(255,255,255,0.06); border-top-left-radius: 20px; border-bottom-left-radius: 20px; padding: 18px 12px; }}\n\
             .vaanam-settings-title {{ font-size: 20px; font-weight: 300; color: rgba(255,255,255,0.92); margin: 4px 8px 12px 8px; }}\n\
             .vaanam-settings-search {{ background-image: none; background-color: rgba(255,255,255,0.06); border-radius: 10px; padding: 8px 10px; font-size: 13px; color: rgba(255,255,255,0.90); border: none; outline: none; margin: 0 4px 12px 4px; }}\n\
             .vaanam-settings-page {{ background-image: none; background-color: transparent; border: none; border-radius: 10px; padding: 8px 10px; font-size: 13px; color: rgba(255,255,255,0.72); box-shadow: none; }}\n\
             .vaanam-settings-page:hover {{ background-image: none; background-color: rgba(255,255,255,0.06); }}\n\
             .vaanam-settings-page-active {{ color: {}; background-image: none; background-color: {}; }}\n\
             .vaanam-settings-config {{ background-image: none; background-color: transparent; border: none; color: rgba(255,255,255,0.35); font-size: 11px; padding: 6px 8px; box-shadow: none; }}\n\
             .vaanam-settings-right {{ padding: 28px; }}\n\
             .vaanam-settings-page-title {{ font-size: 22px; font-weight: 400; color: rgba(255,255,255,0.94); margin-bottom: 18px; }}\n\
             .vaanam-settings-group-title {{ font-size: 11px; letter-spacing: 2px; color: {}; font-weight: 600; margin: 18px 0 8px 2px; }}\n\
             .vaanam-settings-card {{ background-image: none; background-color: rgba(255,255,255,0.04); border-radius: 14px; border: 1px solid rgba(255,255,255,0.06); }}\n\
             .vaanam-settings-row {{ padding: 12px 14px; border-bottom: 1px solid rgba(255,255,255,0.06); }}\n\
             .vaanam-settings-row-last {{ border-bottom: none; }}\n\
             .vaanam-settings-label {{ font-size: 14px; color: rgba(255,255,255,0.92); }}\n\
             .vaanam-settings-help {{ font-size: 12px; color: rgba(255,255,255,0.55); }}\n\
             .vaanam-settings-value {{ font-size: 12px; color: rgba(255,255,255,0.72); font-feature-settings: \"tnum\"; min-width: 64px; }}\n\
             .vaanam-settings-reset {{ background-image: none; background-color: rgba(255,255,255,0.06); border: none; border-radius: 999px; min-width: 24px; min-height: 24px; padding: 0; color: rgba(255,255,255,0.70); box-shadow: none; }}\n\
             .vaanam-settings-reset:hover {{ background-image: none; background-color: rgba(255,255,255,0.12); }}\n\
             .vaanam-settings-choice {{ background-image: none; background-color: rgba(255,255,255,0.06); border: none; border-radius: 8px; padding: 6px 10px; font-size: 12px; color: rgba(255,255,255,0.72); box-shadow: none; }}\n\
             .vaanam-settings-choice-active {{ background-image: none; background-color: {}; color: {}; }}\n\
             .vaanam-settings-text {{ background-image: none; background-color: rgba(255,255,255,0.06); border-radius: 8px; padding: 6px 8px; font-size: 12px; color: rgba(255,255,255,0.90); border: none; outline: none; }}\n\
             .vaanam-settings-font-preview {{ font-size: 12px; color: rgba(255,255,255,0.55); margin-top: 4px; }}\n\
             .vaanam-settings-sky-card {{ background-image: none; background-color: transparent; border: 2px solid transparent; border-radius: 14px; padding: 4px; box-shadow: none; }}\n\
             .vaanam-settings-sky-card:hover {{ background-image: none; background-color: rgba(255,255,255,0.04); }}\n\
             .vaanam-settings-sky-current {{ border: 2px solid {}; background-image: none; background-color: {}; }}\n\
             .vaanam-settings-sky-thumb {{ border-radius: 12px; background-image: none; background-color: rgba(255,255,255,0.04); }}\n\
             .vaanam-settings-sky-shine {{ border-radius: 12px; background-image: none; background-color: rgba(255,255,255,0.0); }}\n\
             .vaanam-settings-sky-card:hover .vaanam-settings-sky-shine {{ background-image: none; background-color: rgba(255,255,255,0.10); }}\n\
             .vaanam-settings-sky-label {{ font-size: 12px; color: rgba(255,255,255,0.78); margin-top: 4px; }}\n\
             .vaanam-settings-sky-check {{ color: {}; font-size: 12px; font-weight: 700; background-image: none; background-color: rgba(9,12,21,0.75); border-radius: 999px; padding: 1px 5px; }}\n\
             .vaanam-settings button:focus-visible {{ outline: 2px solid {}; outline-offset: 1px; }}\n\
             .vaanam-settings switch {{ background-image: none; background-color: rgba(255,255,255,0.14); border: none; }}\n\
             .vaanam-settings switch:checked {{ background-image: none; background-color: {}; }}\n\
             .vaanam-settings scale trough {{ background-image: none; background-color: rgba(255,255,255,0.12); border: none; min-height: 4px; border-radius: 2px; margin: 0; }}\n\
             .vaanam-settings scale highlight {{ background-image: none; background-color: {}; border: none; border-radius: 2px; margin: 0; min-height: 4px; }}\n\
             .vaanam-settings-choice:hover {{ background-image: none; background-color: rgba(255,255,255,0.12); }}\n\
             .vaanam-settings dropdown > button {{ background-image: none; background-color: rgba(255,255,255,0.06); border: none; box-shadow: none; color: rgba(255,255,255,0.90); }}\n\
             .vaanam-settings-nothing {{ font-size: 13px; color: rgba(255,255,255,0.45); padding: 24px 0; }}\n",
            accent,
            soft,
            accent,
            soft,
            accent,
            accent,
            softer,
            accent,
            accent,
            accent,
            accent
        );
        let css = format!("{}{}{}", css, crate::keysview::CSS, crate::profview::CSS);
        crate::omarchy::style(&self.css, &css);
    }

    // -----------------------------------------------------------------------
    // Left column
    // -----------------------------------------------------------------------

    fn build_page_buttons(&self, pages_box: &GtkBox) {
        let mut buttons = Vec::new();
        for (page, title, sign) in settings::pages() {
            let btn = Button::new();
            btn.add_css_class("vaanam-settings-page");
            btn.set_halign(Align::Fill);
            let row = GtkBox::new(Orientation::Horizontal, 8);
            let sign_label = Label::new(Some(sign));
            sign_label.set_size_request(18, -1);
            sign_label.set_xalign(0.5);
            let title_label = Label::new(Some(title));
            title_label.set_xalign(0.0);
            title_label.set_hexpand(true);
            row.append(&sign_label);
            row.append(&title_label);
            btn.set_child(Some(&row));
            crate::a11y::name(&btn, title);
            crate::a11y::note(&btn, "Page");
            let weak = self.weak.borrow().clone();
            let p = *page;
            btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(view) = weak.upgrade() {
                    view.go(p);
                }
            });
});
            pages_box.append(&btn);
            buttons.push((*page, btn));
        }
        *self.page_buttons.borrow_mut() = buttons;
    }

    fn update_page_buttons(&self) {
        let current = self.page.get();
        let buttons = self.page_buttons.borrow();
        for (page, btn) in buttons.iter() {
            let active = *page == current;
            if active {
                btn.add_css_class("vaanam-settings-page-active");
            } else {
                btn.remove_css_class("vaanam-settings-page-active");
            }
            crate::a11y::pressed(btn, active);
        }
    }

    fn wire_search(&self) {
        let weak = self.weak.borrow().clone();
        self.search.connect_changed(move |e| {
 crate::crash::guard("changed", || {
            if let Some(view) = weak.upgrade() {
                if view.suppress.get() {
                    return;
                }
                crate::userkeysglue::settings_closed();
                crate::profview::clear();
                let text = e.text().to_string();
                *view.query.borrow_mut() = text;
                view.rebuild_right();
                view.to_top();
            }
        });
});
    }

    fn wire_config_button(&self, btn: &Button) {
        let weak = self.weak.borrow().clone();
        btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
            if let Some(view) = weak.upgrade() {
                view.emit_change("@open-file", serde_json::Value::Null);
            }
        });
});
    }

    // -----------------------------------------------------------------------
    // Right side
    // -----------------------------------------------------------------------

    fn rebuild_right(&self) {
        // GTK moves the keyboard to the first part of the page when its widget goes away,
        // and one change builds the page up to three times: only the first place counts.
        if self.landing.borrow().is_none() {
            if let Some(f) = keyboard_in(&self.right_box) {
                let list = stops(self.right_box.upcast_ref::<gtk4::Widget>());
                let mut found: Option<usize> = None;
                let mut cur = Some(f.clone());
                while let Some(c) = cur {
                    if let Some(i) = list.iter().position(|w| w == &c) {
                        found = Some(i);
                        break;
                    }
                    cur = c.parent();
                }
                let old = found.unwrap_or(0);
                let (want, own) = match found.and_then(|i| list.get(i)) {
                    Some(w) => (Some(w.widget_name().to_string()), is_our_name(w)),
                    None => (Some(f.widget_name().to_string()), is_our_name(&f)),
                };
                *self.landing.borrow_mut() = Some((want, own, old));
                let weak = self.weak.borrow().clone();
                crate::timers::timeout_add_local_once(Duration::from_millis(20), move || {
                    if let Some(view) = weak.upgrade() {
                        view.land();
                    }
                });
            }
        }
        self.fill_right();
    }

    fn land(&self) {
        let place = self.landing.borrow_mut().take();
        let undo = self.undo.take();
        let Some((want, own, old)) = place else { return };
        // A form gives the keyboard to its own field.
        if !self.open.get() || crate::profview::has_form() || crate::wsview::has_form() {
            return;
        }
        let list = stops(self.right_box.upcast_ref::<gtk4::Widget>());
        let names: Vec<String> = list.iter().map(|w| w.widget_name().to_string()).collect();
        if let Some(w) = landing(&names, want.as_deref(), own, undo, old).and_then(|i| list.get(i)) {
            w.grab_focus();
            return;
        }
        let page = self.page.get();
        let btn = self
            .page_buttons
            .borrow()
            .iter()
            .find(|(p, _)| *p == page)
            .map(|(_, b)| b.clone());
        if let Some(b) = btn {
            b.grab_focus();
        }
    }

    fn fill_right(&self) {
        self.cancel_slider_timers();
        self.controls.borrow_mut().clear();

        while let Some(child) = self.right_box.first_child() {
            self.right_box.remove(&child);
        }

        let query = self.query.borrow().clone();
        let page = self.page.get();
        let items = visible_items(page, &query);
        let q = query.trim();

        if !q.is_empty() {
            let title = Label::new(Some("Search"));
            title.add_css_class("vaanam-settings-page-title");
            title.set_xalign(0.0);
            crate::a11y::role(&title, gtk4::AccessibleRole::Heading);
            self.right_box.append(&title);
        } else {
            let title = Label::new(Some(page_title(page)));
            title.add_css_class("vaanam-settings-page-title");
            title.set_xalign(0.0);
            crate::a11y::role(&title, gtk4::AccessibleRole::Heading);
            self.right_box.append(&title);
        }

        let show_keys = (page == Page::Keys && q.is_empty())
            || (!q.is_empty() && q.chars().count() >= 2);
        let keys_box = if show_keys {
            let weak = self.weak.borrow().clone();
            let emit: Rc<dyn Fn(&str, &str)> = Rc::new(move |what: &str, id: &str| {
                if let Some(view) = weak.upgrade() {
                    view.emit_change(what, serde_json::json!(id));
                }
            });
            crate::keysview::build(q, emit)
        } else {
            None
        };

        let show_profiles = (page == Page::Profiles && q.is_empty()) || q.chars().count() >= 2;
        let (profiles_box, workspaces_box) = if show_profiles {
            let root = self.root_value.borrow().clone();
            let lists = self.lists.borrow().clone();
            let back = self.back.borrow().clone();
            let weak = self.weak.borrow().clone();
            let emit: Rc<dyn Fn(&str, serde_json::Value)> =
                Rc::new(move |what: &str, value: serde_json::Value| {
                    if let Some(view) = weak.upgrade() {
                        if what == "@prof:redraw" {
                            let weak2 = Rc::downgrade(&view);
                            crate::timers::idle_add_local_once(move || {
                                if let Some(v) = weak2.upgrade() {
                                    v.rebuild();
                                }
                            });
                        } else {
                            view.emit_change(what, value);
                        }
                    }
                });
            let pb = crate::profview::build(&root, &query, &lists, back, emit.clone());
            let wb = crate::wsview::build(
                &crate::wsglue::items(),
                crate::wsglue::undo_name(),
                &query,
                emit,
            );
            (pb, wb)
        } else {
            (None, None)
        };

        if items.is_empty()
            && keys_box.is_none()
            && profiles_box.is_none()
            && workspaces_box.is_none()
        {
            let nothing = Label::new(Some("Nothing found"));
            nothing.add_css_class("vaanam-settings-nothing");
            nothing.set_xalign(0.0);
            self.right_box.append(&nothing);
            return;
        }

        let groups = group_items(&items);
        for (group_name, group_items) in groups {
            let group_title = Label::new(Some(&group_name.to_uppercase()));
            group_title.add_css_class("vaanam-settings-group-title");
            group_title.set_xalign(0.0);
            crate::a11y::role(&group_title, gtk4::AccessibleRole::Heading);
            self.right_box.append(&group_title);

            let card = GtkBox::new(Orientation::Vertical, 0);
            card.add_css_class("vaanam-settings-card");
            let last = group_items.len().saturating_sub(1);
            for (idx, item) in group_items.iter().enumerate() {
                let row = self.build_row(item, idx == last);
                card.append(&row);
            }
            self.right_box.append(&card);
        }

        if let Some(kb) = keys_box {
            self.right_box.append(&kb);
        }
        if let Some(pb) = profiles_box {
            self.right_box.append(&pb);
        }
        if let Some(wb) = workspaces_box {
            self.right_box.append(&wb);
        }
    }

    fn build_row(&self, item: &'static Item, last: bool) -> GtkBox {
        // The sky pictures need the whole width: the text goes above them.
        let wide = matches!(item.kind, Kind::Sky);
        let row = GtkBox::new(if wide { Orientation::Vertical } else { Orientation::Horizontal }, 12);
        row.add_css_class("vaanam-settings-row");
        if last {
            row.add_css_class("vaanam-settings-row-last");
        }
        row.set_hexpand(true);

        let text_box = GtkBox::new(Orientation::Vertical, 2);
        text_box.set_hexpand(true);
        text_box.set_valign(Align::Center);

        let label = Label::new(Some(item.label));
        label.add_css_class("vaanam-settings-label");
        label.set_xalign(0.0);
        text_box.append(&label);

        let mut help_text = item.help.to_string();
        if item.restart {
            if !help_text.is_empty() {
                help_text.push(' ');
            }
            help_text.push_str("after a restart");
        }
        let help = Label::new(Some(&help_text));
        help.add_css_class("vaanam-settings-help");
        help.set_xalign(0.0);
        help.set_wrap(true);
        help.set_max_width_chars(46);
        text_box.append(&help);

        row.append(&text_box);

        let right = GtkBox::new(Orientation::Horizontal, 8);
        right.set_valign(Align::Center);
        right.set_halign(if wide { Align::Start } else { Align::End });

        let root = self.root_value.borrow().clone();
        let shown = settings::shown(&root, item.key);
        if !wide && !is_default(&root, item.key) {
            let reset = Button::new();
            reset.add_css_class("vaanam-settings-reset");
            reset.set_label("\u{21ba}");
            crate::a11y::name(&reset, &format!("Reset {}", item.label));
            let weak = self.weak.borrow().clone();
            let key = item.key;
            reset.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(view) = weak.upgrade() {
                    if let Some(def) = settings::default_of(key) {
                        view.set_value(key, def);
                    }
                }
            });
});
            right.append(&reset);
        }

        let control = self.build_control(item, &shown);
        right.append(&control);
        row.append(&right);

        row
    }

    fn build_control(&self, item: &'static Item, shown: &serde_json::Value) -> gtk4::Widget {
        match &item.kind {
            Kind::Switch => {
                let sw = Switch::new();
                sw.set_active(shown.as_bool().unwrap_or(false));
                crate::a11y::name(&sw, item.label);
                let weak = self.weak.borrow().clone();
                let key = item.key;
                sw.connect_active_notify(move |s| {
 crate::crash::guard("active_notify", || {
                    if let Some(view) = weak.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        view.emit_change(key, serde_json::json!(s.is_active()));
                    }
                });
});
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Switch {
                        widget: sw.clone(),
                    },
                );
                sw.upcast()
            }
            Kind::Slider { min, max, step, .. } => {
                let scale = Scale::with_range(Orientation::Horizontal, *min, *max, *step);
                scale.set_draw_value(false);
                scale.set_size_request(SLIDER_W, -1);
                scale.set_hexpand(false);
                let val = shown.as_f64().unwrap_or(*min);
                scale.set_value(val);
                crate::a11y::name(&scale, item.label);

                let value_label = Label::new(Some(&slider_text(item, shown)));
                value_label.add_css_class("vaanam-settings-value");
                value_label.set_xalign(0.0);
                value_label.set_size_request(64, -1);
                let shown_text = slider_text(item, shown);
                scale.update_property(&[gtk4::accessible::Property::ValueText(&shown_text)]);

                let weak = self.weak.borrow().clone();
                let key = item.key;
                let item_ref = item;
                let value_label_c = value_label.clone();
                scale.connect_value_changed(move |s| {
 crate::crash::guard("value_changed", || {
                    if let Some(view) = weak.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        let v = s.value();
                        let text = slider_text(item_ref, &serde_json::json!(v));
                        value_label_c.set_text(&text);
                        s.update_property(&[gtk4::accessible::Property::ValueText(&text)]);
                        view.queue_slider_change(key, v);
                    }
                });
});

                let row_box = GtkBox::new(Orientation::Horizontal, 8);
                row_box.append(&scale);
                row_box.append(&value_label);
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Slider {
                        scale: scale.clone(),
                        value_label: value_label.clone(),
                        item,
                    },
                );
                row_box.upcast()
            }
            Kind::Choice(choices) => {
                let row_box = GtkBox::new(Orientation::Horizontal, 0);
                row_box.set_halign(Align::End);
                let current = shown.as_str().unwrap_or("");
                let mut buttons = Vec::new();
                for &(val, label) in choices.iter() {
                    let btn = Button::new();
                    btn.add_css_class("vaanam-settings-choice");
                    btn.set_label(label);
                    if val == current {
                        btn.add_css_class("vaanam-settings-choice-active");
                    }
                    crate::a11y::name(&btn, &format!("{}: {}", item.label, label));
                    crate::a11y::pressed(&btn, val == current);
                    let weak = self.weak.borrow().clone();
                    let key = item.key;
                    let val_s = val.to_string();
                    btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                        if let Some(view) = weak.upgrade() {
                            if view.suppress.get() {
                                return;
                            }
                            view.set_value(key, serde_json::json!(val_s));
                        }
                    });
});
                    row_box.append(&btn);
                    buttons.push((val.to_string(), btn));
                }
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Choice { buttons },
                );
                row_box.upcast()
            }
            Kind::Text { .. } => {
                let entry = Entry::new();
                entry.add_css_class("vaanam-settings-text");
                entry.set_size_request(TEXT_W, -1);
                entry.set_text(shown.as_str().unwrap_or(""));
                crate::a11y::name(&entry, item.label);
                let weak = self.weak.borrow().clone();
                let key = item.key;
                let entry_c = entry.clone();
                entry.connect_activate(move |e| {
 crate::crash::guard("activate", || {
                    if let Some(view) = weak.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        view.emit_change(key, serde_json::json!(e.text().to_string()));
                    }
                });
});
                let weak2 = self.weak.borrow().clone();
                let key2 = item.key;
                let entry_c2 = entry_c.clone();
                let focus = gtk4::EventControllerFocus::new();
                focus.connect_leave(move |_| {
 crate::crash::guard("leave", || {
                    if let Some(view) = weak2.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        view.emit_change(key2, serde_json::json!(entry_c2.text().to_string()));
                    }
                });
});
                entry.add_controller(focus);
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Text {
                        entry: entry.clone(),
                    },
                );
                entry.upcast()
            }
            Kind::Font => {
                let fonts = self.fonts.borrow().clone();
                let current = shown.as_str().unwrap_or("");
                let (list, idx) = font_choice(&fonts, current, crate::os::default_font());
                let refs: Vec<&str> = list.iter().map(|s| s.as_str()).collect();
                let dropdown = DropDown::from_strings(&refs);
                dropdown.set_enable_search(true);
                dropdown.set_size_request(TEXT_W, -1);
                dropdown.set_selected(idx as u32);
                crate::a11y::drop_name(&dropdown, item.label);

                let preview = Label::new(None);
                preview.add_css_class("vaanam-settings-font-preview");
                preview.set_xalign(0.0);
                preview.set_markup(&font_preview_markup(current));

                let weak = self.weak.borrow().clone();
                let key = item.key;
                let fonts_c = list.clone();
                let preview_c = preview.clone();
                dropdown.connect_selected_notify(move |d| {
 crate::crash::guard("selected_notify", || {
                    if let Some(view) = weak.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        let idx = d.selected() as usize;
                        if let Some(font) = fonts_c.get(idx) {
                            preview_c.set_markup(&font_preview_markup(font));
                            view.emit_change(key, serde_json::json!(font.clone()));
                        }
                    }
                });
});

                let col_box = GtkBox::new(Orientation::Vertical, 4);
                col_box.append(&dropdown);
                col_box.append(&preview);
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Font {
                        dropdown: dropdown.clone(),
                        preview: preview.clone(),
                        fonts: list,
                    },
                );
                col_box.upcast()
            }
            Kind::Sky => {
                let skies = self.skies.borrow().clone();
                let current = shown.as_str().unwrap_or("sky").to_string();
                let flow = FlowBox::new();
                flow.set_selection_mode(gtk4::SelectionMode::None);
                flow.set_homogeneous(true);
                flow.set_column_spacing(12);
                flow.set_row_spacing(12);
                flow.set_halign(Align::Start);
                let cols = card_columns(self.win_w.get() - LEFT_W - 120);
                flow.set_max_children_per_line(cols as u32);
                flow.set_min_children_per_line(cols as u32);

                let mut buttons = Vec::new();
                for (name, label) in skies.iter() {
                    let card = self.build_sky_card(name, label, name == &current);
                    flow.append(&card);
                    buttons.push((name.clone(), card));
                }
                self.controls.borrow_mut().insert(
                    item.key.to_string(),
                    Control::Sky { buttons },
                );
                flow.upcast()
            }
            Kind::Scheme => {
                let current = shown.as_str().unwrap_or("");
                let first = if item.key == "colours" {
                    "Colours of the sky"
                } else {
                    "The same as always"
                };
                let schemes = self.lists.borrow().schemes.clone();
                let weak = self.weak.borrow().clone();
                let key = item.key;
                let on_pick: Rc<dyn Fn(&str)> = Rc::new(move |id: &str| {
                    if let Some(view) = weak.upgrade() {
                        if view.suppress.get() {
                            return;
                        }
                        view.emit_change(key, serde_json::json!(id));
                    }
                });
                let box_widget = crate::profview::scheme_choice(
                    current,
                    first,
                    &schemes,
                    item.label,
                    on_pick,
                );
                self.controls
                    .borrow_mut()
                    .insert(item.key.to_string(), Control::Scheme);
                box_widget.upcast()
            }
        }
    }

    fn build_sky_card(&self, name: &str, label: &str, current: bool) -> Button {
        let btn = Button::new();
        btn.add_css_class("vaanam-settings-sky-card");
        if current {
            btn.add_css_class("vaanam-settings-sky-current");
        }
        btn.set_size_request(SKY_CARD_W + 8, SKY_CARD_H + 28);
        crate::a11y::name(&btn, &format!("Sky: {}", label));
        crate::a11y::pressed(&btn, current);

        let content = GtkBox::new(Orientation::Vertical, 4);
        content.set_halign(Align::Center);

        let overlay = Overlay::new();
        overlay.set_size_request(SKY_CARD_W, SKY_CARD_H);
        overlay.add_css_class("vaanam-settings-sky-thumb");

        let thumb = crate::omarchyglue::picture(name, SKY_CARD_W, SKY_CARD_H)
            .or_else(|| self.sky_picture(name))
            .unwrap_or_else(|| self.sky_gradient_widget(name));
        overlay.set_child(Some(&thumb));

        let shine = GtkBox::new(Orientation::Vertical, 0);
        shine.add_css_class("vaanam-settings-sky-shine");
        shine.set_hexpand(true);
        shine.set_vexpand(true);
        overlay.add_overlay(&shine);

        if current {
            let check = Label::new(Some("\u{2713}"));
            check.add_css_class("vaanam-settings-sky-check");
            check.set_halign(Align::End);
            check.set_valign(Align::Start);
            check.set_margin_top(6);
            check.set_margin_end(6);
            overlay.add_overlay(&check);
        }

        content.append(&overlay);

        let name_label = Label::new(Some(label));
        name_label.add_css_class("vaanam-settings-sky-label");
        name_label.set_xalign(0.5);
        content.append(&name_label);

        btn.set_child(Some(&content));

        let weak = self.weak.borrow().clone();
        let name_s = name.to_string();
        btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
            if let Some(view) = weak.upgrade() {
                if view.suppress.get() {
                    return;
                }
                view.set_value("theme", serde_json::json!(name_s));
            }
        });
});

        btn
    }

    /// The real picture of the sky, or None when there is none for this name.
    fn sky_picture(&self, name: &str) -> Option<gtk4::Widget> {
        let bytes = gtk4::glib::Bytes::from_static(crate::skythumbs::get(name)?);
        let texture = gtk4::gdk::Texture::from_bytes(&bytes).ok()?;
        let pic = gtk4::Picture::for_paintable(&texture);
        pic.set_content_fit(gtk4::ContentFit::Cover);
        pic.set_can_shrink(true);
        pic.set_size_request(SKY_CARD_W, SKY_CARD_H);
        pic.set_overflow(gtk4::Overflow::Hidden);
        pic.add_css_class("vaanam-settings-sky-thumb");
        Some(pic.upcast())
    }

    fn sky_gradient_widget(&self, name: &str) -> gtk4::Widget {
        let (c1, c2) = sky_colors(name);
        let box_widget = GtkBox::new(Orientation::Vertical, 0);
        box_widget.set_size_request(SKY_CARD_W, SKY_CARD_H);
        box_widget.add_css_class("vaanam-settings-sky-thumb");
        let class_name = format!("vaanam-sky-grad-{}", name.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
        box_widget.add_css_class(&class_name);
        let provider = gtk4::CssProvider::new();
        crate::omarchy::style(&provider, &format!(
            ".{} {{ background-image: linear-gradient(135deg, {}, {}); border-radius: 12px; }}",
            class_name, c1, c2
        ));
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        box_widget.upcast()
    }

    // -----------------------------------------------------------------------
    // Values and changes
    // -----------------------------------------------------------------------

    fn emit_change(&self, key: &str, value: serde_json::Value) {
        if self.suppress.get() {
            return;
        }
        if !key.starts_with('@') {
            let mut root = self.root_value.borrow_mut();
            let _ = settings::set(&mut root, key, value.clone());
        }
        let undo = if key == "@ws:delete" {
            Some("undo-workspace")
        } else if key.ends_with(":delete") {
            Some("undo-profile")
        } else {
            None
        };
        self.undo.set(undo);
        let cb = self.change_cb.borrow().clone();
        if let Some(f) = cb {
            f(key, value);
        }
    }

    pub fn focus_name(&self) -> String {
        match keyboard_in(&self.right_box) {
            Some(f) => f.widget_name().to_string(),
            None => "-".to_string(),
        }
    }

    pub fn focus_on(&self, name: &str) -> bool {
        let list = stops(self.right_box.upcast_ref::<gtk4::Widget>());
        for w in list {
            if w.widget_name() == name {
                w.grab_focus();
                return true;
            }
        }
        false
    }

    pub fn press_focus(&self) -> bool {
        let f = match keyboard_in(&self.right_box) {
            Some(f) => f,
            None => return false,
        };
        let list = stops(self.right_box.upcast_ref::<gtk4::Widget>());
        let mut cur: Option<gtk4::Widget> = Some(f);
        while let Some(c) = cur {
            if list.iter().any(|w| w == &c) {
                if let Ok(btn) = c.downcast::<Button>() {
                    btn.activate();
                    return true;
                }
                return false;
            }
            cur = c.parent();
        }
        false
    }

    fn apply_control_value(&self, item: &'static Item, value: &serde_json::Value) {
        let controls = self.controls.borrow();
        let ctrl = match controls.get(item.key) {
            Some(c) => c,
            None => return,
        };
        match ctrl {
            Control::Switch { widget } => {
                widget.set_active(value.as_bool().unwrap_or(false));
            }
            Control::Slider {
                scale,
                value_label,
                item: item_ref,
            } => {
                let v = value.as_f64().unwrap_or(0.0);
                scale.set_value(v);
                let text = slider_text(item_ref, value);
                value_label.set_text(&text);
                scale.update_property(&[gtk4::accessible::Property::ValueText(&text)]);
            }
            Control::Choice { buttons } => {
                let current = value.as_str().unwrap_or("");
                for (val, btn) in buttons.iter() {
                    let active = val == current;
                    if active {
                        btn.add_css_class("vaanam-settings-choice-active");
                    } else {
                        btn.remove_css_class("vaanam-settings-choice-active");
                    }
                    crate::a11y::pressed(btn, active);
                }
            }
            Control::Text { entry } => {
                entry.set_text(value.as_str().unwrap_or(""));
            }
            Control::Font {
                dropdown,
                preview,
                fonts,
            } => {
                let current = value.as_str().unwrap_or("");
                let raw = if current.trim().is_empty() {
                    crate::os::default_font()
                } else {
                    current
                };
                let family = font_family(raw);
                let lower = family.to_lowercase();
                let idx = fonts
                    .iter()
                    .position(|f| f == family)
                    .or_else(|| fonts.iter().position(|f| f.to_lowercase() == lower));
                if let Some(i) = idx {
                    dropdown.set_selected(i as u32);
                }
                preview.set_markup(&font_preview_markup(current));
            }
            Control::Sky { buttons } => {
                let current = value.as_str().unwrap_or("sky");
                for (name, btn) in buttons.iter() {
                    let active = name == current;
                    if active {
                        btn.add_css_class("vaanam-settings-sky-current");
                    } else {
                        btn.remove_css_class("vaanam-settings-sky-current");
                    }
                    crate::a11y::pressed(btn, active);
                }
            }
            Control::Scheme => {}
        }
    }

    fn queue_slider_change(&self, key: &str, value: f64) {
        let now = Instant::now();
        let last = self.slider_last.borrow().get(key).copied();
        let due = match last {
            Some(t) => now.duration_since(t) >= Duration::from_millis(SLIDER_THROTTLE_MS),
            None => true,
        };
        if due {
            *self.slider_last.borrow_mut().entry(key.to_string()).or_insert(now) = now;
            self.emit_change(key, serde_json::json!(value));
            return;
        }
        *self.slider_pending.borrow_mut().entry(key.to_string()).or_insert(value) = value;
        if self.slider_timers.borrow().contains_key(key) {
            return;
        }
        let weak = self.weak.borrow().clone();
        let key_s = key.to_string();
        let id = crate::timers::timeout_add_local_once(
            Duration::from_millis(SLIDER_THROTTLE_MS),
            move || {
                if let Some(view) = weak.upgrade() {
                    view.slider_timers.borrow_mut().remove(&key_s);
                    let pending = view.slider_pending.borrow_mut().remove(&key_s);
                    if let Some(v) = pending {
                        *view.slider_last.borrow_mut().entry(key_s.clone()).or_insert(Instant::now()) = Instant::now();
                        view.emit_change(&key_s, serde_json::json!(v));
                    }
                }
            },
        );
        self.slider_timers.borrow_mut().insert(key.to_string(), id);
    }

    fn cancel_slider_timers(&self) {
        let mut timers = self.slider_timers.borrow_mut();
        for (_, id) in timers.drain() {
            id.stop();
        }
        self.slider_pending.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn page_from_name_matches_title_and_sign() {
        assert_eq!(page_from_name("Look"), Some(Page::Look));
        assert_eq!(page_from_name("look"), Some(Page::Look));
        assert_eq!(page_from_name("L"), Some(Page::Look));
        assert_eq!(page_from_name("Text"), Some(Page::Text));
        assert_eq!(page_from_name("nope"), None);
    }

    #[test]
    fn items_for_page_returns_only_that_page() {
        let look = items_for_page(Page::Look);
        assert!(!look.is_empty());
        assert!(look.iter().all(|i| i.page == Page::Look));
    }

    #[test]
    fn visible_items_uses_search_when_query_is_set() {
        let all = visible_items(Page::Look, "");
        assert!(all.iter().all(|i| i.page == Page::Look));
        let hits = visible_items(Page::Look, "sky stars");
        assert!(hits.iter().any(|i| i.key == "sky_stars"));
    }

    #[test]
    fn group_items_keeps_first_seen_order() {
        let items = items_for_page(Page::Look);
        let groups = group_items(&items);
        assert!(!groups.is_empty());
        let mut seen = Vec::new();
        for (name, _) in &groups {
            assert!(!seen.contains(name));
            seen.push(*name);
        }
    }

    #[test]
    fn card_columns_fit_the_width() {
        assert_eq!(card_columns(400), 2);
        assert_eq!(card_columns(550), 3);
        assert_eq!(card_columns(739), 3);
        assert_eq!(card_columns(740), 4);
        assert_eq!(card_columns(1200), 4);
    }

    #[test]
    fn state_line_format() {
        let s = state_line_parts(true, "Look", 8, "", "aurora");
        assert_eq!(s, "SETTINGS open=true page=Look rows=8 query=\"\" sky=aurora");
    }

    #[test]
    fn slider_text_dim_null_is_auto() {
        let item = item_by_key("dim").unwrap();
        assert_eq!(slider_text(item, &json!(null)), "auto");
        assert_eq!(slider_text(item, &json!(0.5)), "50 %");
    }

    #[test]
    fn is_default_compares_shown_with_default() {
        let root = json!({});
        assert!(is_default(&root, "fps"));
        let root = json!({"fps": 60});
        assert!(!is_default(&root, "fps"));
    }

    #[test]
    fn hex_to_rgb_parses_short_and_long() {
        assert_eq!(hex_to_rgb("#ff0080"), (255, 0, 128));
        assert_eq!(hex_to_rgb("#f08"), (255, 0, 136));
        // "bad" is a valid 3-digit hex (#bbaadd); use a string that is not hex.
        assert_eq!(hex_to_rgb("xyz"), (255, 255, 255));
    }

    #[test]
    fn rgb_hex_clamps() {
        assert_eq!(rgb_hex([0.0, 0.5, 1.0]), "#0080ff");
        assert_eq!(rgb_hex([-1.0, 2.0, 0.0]), "#00ff00");
    }

    #[test]
    fn font_preview_markup_escapes() {
        let m = font_preview_markup("A&B");
        assert!(m.contains("font_family=\"A&amp;B\""));
        assert!(m.contains("The quick brown fox"));
    }

    #[test]
    fn sky_theme_name_reads_theme() {
        let root = json!({"theme": "ember"});
        assert_eq!(sky_theme_name(&root), "ember");
        // An empty root falls back to the default theme from the settings table.
        let root = json!({});
        let default_theme = settings::shown(&root, "theme");
        assert_eq!(sky_theme_name(&root), default_theme.as_str().unwrap_or("sky"));
    }

    #[test]
    fn normalize_value_clamps_slider() {
        let root = json!({});
        let v = normalize_value(&root, "fps", json!(9999)).unwrap();
        assert_eq!(v, json!(60));
    }

    #[test]
    fn landing_finds_a_moved_rule_by_name() {
        let names = vec![
            "Up".to_string(),
            "Change".to_string(),
            "Delete".to_string(),
        ];
        assert_eq!(landing(&names, Some("Up"), true, None, 2), Some(0));
    }

    #[test]
    fn landing_gone_own_name_is_none() {
        let names = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        assert_eq!(landing(&names, Some("gone"), true, None, 1), None);
    }

    #[test]
    fn landing_type_name_at_same_number_stays() {
        let names = vec!["GtkText".to_string(), "B".to_string()];
        assert_eq!(landing(&names, Some("GtkText"), false, None, 0), Some(0));
    }

    #[test]
    fn landing_type_name_moved_away_is_none() {
        let names = vec!["B".to_string(), "GtkText".to_string()];
        assert_eq!(landing(&names, Some("GtkText"), false, None, 0), None);
    }

    #[test]
    fn landing_own_name_that_moved_is_found() {
        let names = vec!["B".to_string(), "A".to_string()];
        assert_eq!(landing(&names, Some("A"), true, None, 0), Some(1));
    }

    #[test]
    fn landing_prefers_undo_after_a_delete() {
        let names = vec!["A".to_string(), "undo-profile".to_string(), "B".to_string()];
        assert_eq!(landing(&names, Some("B"), true, Some("undo-profile"), 2), Some(1));
    }

    #[test]
    fn landing_prefers_the_undo_of_the_right_kind() {
        let names = vec![
            "undo-profile".to_string(),
            "undo-workspace".to_string(),
            "A".to_string(),
        ];
        assert_eq!(
            landing(&names, Some("A"), true, Some("undo-workspace"), 2),
            Some(1)
        );
    }

    #[test]
    fn landing_of_an_empty_list_is_none() {
        assert_eq!(landing(&[], Some("A"), true, None, 0), None);
        assert_eq!(landing(&[], None, false, Some("undo-profile"), 0), None);
    }

    #[test]
    fn font_choice_finds_family() {
        let fonts = vec!["Ubuntu Mono".to_string(), "Hack".to_string()];
        let (list, idx) = font_choice(&fonts, "Ubuntu Mono 13", "Ubuntu Mono 13");
        assert_eq!(idx, 0);
        assert_eq!(list, fonts);
        let (list, idx) = font_choice(&fonts, "", "Ubuntu Mono 13");
        assert_eq!(idx, 0);
        assert_eq!(list, fonts);
        let (list, idx) = font_choice(&fonts, "ubuntu mono", "Ubuntu Mono 13");
        assert_eq!(idx, 0);
        assert_eq!(list, fonts);
        let (list, idx) = font_choice(&fonts, "Hack", "Ubuntu Mono 13");
        assert_eq!(idx, 1);
        assert_eq!(list, fonts);
    }

    #[test]
    fn font_choice_prepends_unknown() {
        let fonts = vec!["Ubuntu Mono".to_string()];
        let (list, idx) = font_choice(&fonts, "Fira Code 12", "Ubuntu Mono 13");
        assert_eq!(idx, 0);
        assert_eq!(list, vec!["Fira Code".to_string(), "Ubuntu Mono".to_string()]);
    }
}
