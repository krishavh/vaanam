//! lensview.rs: the lens panel (GTK 4).
//!
//! Shows a `crate::lens::View` over the terminal: a sortable, filterable
//! table with export buttons, or a foldable tree. The panel never writes a
//! file; it reports copies with `connect_copy` and closing with
//! `connect_closed`.

#![allow(dead_code)] // lens view: wired into the window in the next step

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, ColumnView, ColumnViewColumn, Entry, Label, ListItem, ListView,
    Orientation, ScrolledWindow, SignalListItemFactory, SingleSelection,
};

use crate::lens::{self, Col, Node, Table, View};

#[allow(dead_code)] // lens view: wired into the window in the next step
type CopyCb = Rc<RefCell<Option<Rc<dyn Fn(&str, &str)>>>>;
#[allow(dead_code)] // lens view: wired into the window in the next step
type ClosedCb = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

const PANEL_MAX_W: i32 = 1200;
const PANEL_MAX_H: i32 = 760;
const ROW_H: i32 = 26;
const TREE_INDENT: i32 = 18;
const PAGE_STEP: u32 = 10;
const MAX_TREE_LINES: usize = 20_000;

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Table,
    Tree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortDir {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SortState {
    col: usize,
    dir: SortDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    Number,
    Bool,
    Null,
    Container,
    String,
}

#[derive(Debug, Clone)]
struct TreeLine {
    depth: usize,
    key: String,
    value: String,
    path: String,
    has_children: bool,
    open: bool,
}

fn is_numeric_kind(kind: Col) -> bool {
    matches!(kind, Col::Number | Col::Size | Col::Percent | Col::Time)
}

fn cycle_sort(current: Option<SortState>, col: usize, kind: Col) -> Option<SortState> {
    let first = if is_numeric_kind(kind) {
        SortDir::Down
    } else {
        SortDir::Up
    };
    match current {
        Some(s) if s.col == col => {
            if s.dir == first {
                Some(SortState {
                    col,
                    dir: match first {
                        SortDir::Down => SortDir::Up,
                        SortDir::Up => SortDir::Down,
                    },
                })
            } else {
                None
            }
        }
        _ => Some(SortState { col, dir: first }),
    }
}

fn sort_name(sort: Option<SortState>) -> String {
    match sort {
        Some(s) => format!(
            "{}:{}",
            s.col,
            match s.dir {
                SortDir::Down => "down",
                SortDir::Up => "up",
            }
        ),
        None => "none".to_string(),
    }
}

fn compute_shown(table: &Table, query: &str, sort: Option<SortState>) -> Vec<usize> {
    let filtered = lens::filter(table, query);
    match sort {
        Some(s) if s.col < table.head.len() => {
            let sorted = lens::sort(table, s.col, s.dir == SortDir::Down);
            let keep: HashSet<usize> = filtered.into_iter().collect();
            sorted.into_iter().filter(|i| keep.contains(i)).collect()
        }
        _ => filtered,
    }
}

fn parse_percent_share(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches('%').trim();
    t.parse::<f64>().ok()
}

fn parse_size_share(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len()
        && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'-' || bytes[i] == b'+')
    {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let num: f64 = t[..i].parse().ok()?;
    let rest = t[i..].trim().to_ascii_lowercase();
    let mult = match rest.as_str() {
        "" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "p" | "pb" | "pib" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "e" | "eb" | "eib" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(num * mult)
}

fn column_max(table: &Table, col: usize) -> f64 {
    let kind = table.kinds.get(col).copied().unwrap_or(Col::Text);
    let mut max = 0.0f64;
    for row in &table.rows {
        let cell = row.get(col).map(|s| s.as_str()).unwrap_or("");
        let v = match kind {
            Col::Percent => parse_percent_share(cell),
            Col::Size => parse_size_share(cell),
            _ => None,
        };
        if let Some(v) = v {
            if v > max {
                max = v;
            }
        }
    }
    max
}

fn value_kind(short: &str) -> ValueKind {
    let t = short.trim();
    if t.is_empty() {
        return ValueKind::String;
    }
    if t == "true" || t == "false" {
        return ValueKind::Bool;
    }
    if t == "null" {
        return ValueKind::Null;
    }
    if t.starts_with('[') || t.starts_with('{') {
        return ValueKind::Container;
    }
    if t.parse::<f64>().is_ok() {
        return ValueKind::Number;
    }
    ValueKind::String
}

fn display_value(short: &str) -> String {
    match value_kind(short) {
        ValueKind::String => format!("\"{}\"", short.replace('"', "\\\"")),
        _ => short.to_string(),
    }
}

fn parent_path(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let dot = path.rfind('.');
    let bracket = path.rfind('[');
    let pos = match (dot, bracket) {
        (Some(d), Some(b)) => Some(d.max(b)),
        (Some(d), None) => Some(d),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    match pos {
        Some(0) => Some(String::new()),
        Some(p) => Some(path[..p].to_string()),
        None => Some(String::new()),
    }
}

fn tree_lines_from_flat(
    flat: &[(usize, String, String, String, bool)],
    open_paths: &HashSet<String>,
) -> Vec<TreeLine> {
    flat.iter()
        .map(|(depth, key, value, path, has_children)| TreeLine {
            depth: *depth,
            key: key.clone(),
            value: value.clone(),
            path: path.clone(),
            has_children: *has_children,
            open: open_paths.contains(path),
        })
        .collect()
}

fn filter_tree_lines(lines: &[TreeLine], query: &str) -> Vec<TreeLine> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return lines.to_vec();
    }
    let mut keep: HashSet<String> = HashSet::new();
    for line in lines {
        let hay_key = line.key.to_lowercase();
        let hay_val = line.value.to_lowercase();
        let hay_path = line.path.to_lowercase();
        if hay_key.contains(&q) || hay_val.contains(&q) || hay_path.contains(&q) {
            keep.insert(line.path.clone());
            let mut p = parent_path(&line.path);
            while let Some(pp) = p {
                if pp.is_empty() {
                    keep.insert(String::new());
                    break;
                }
                keep.insert(pp.clone());
                p = parent_path(&pp);
            }
        }
    }
    lines
        .iter()
        .filter(|l| keep.contains(&l.path))
        .cloned()
        .collect()
}

fn state_line_parts(
    open: bool,
    kind: &str,
    rows: usize,
    shown: usize,
    cols: usize,
    sort: &str,
    query: &str,
) -> String {
    format!(
        "LENS open={} kind={} rows={} shown={} cols={} sort={} query=\"{}\"",
        open, kind, rows, shown, cols, sort, query
    )
}

fn css_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn cell_text(table: &Table, row: usize, col: usize) -> String {
    table
        .rows
        .get(row)
        .and_then(|r| r.get(col))
        .cloned()
        .unwrap_or_default()
}

fn row_tsv(table: &Table, row: usize) -> String {
    match table.rows.get(row) {
        Some(r) => r.join("\t"),
        None => String::new(),
    }
}

fn tree_line_copy_value(line: &TreeLine) -> String {
    display_value(&line.value)
}

fn tree_line_copy_path(line: &TreeLine) -> String {
    if line.path.is_empty() {
        ".".to_string()
    } else {
        line.path.clone()
    }
}

// ---------------------------------------------------------------------------
// LensView
// ---------------------------------------------------------------------------

#[allow(dead_code)] // lens view: wired into the window in the next step
pub struct LensView {
    root: GtkBox,
    title_label: Label,
    count_label: Label,
    filter: Entry,
    content: GtkBox,
    footer: GtkBox,
    notes_label: Label,
    css: gtk4::CssProvider,
    accent: RefCell<String>,
    font: RefCell<String>,
    open: Cell<bool>,
    kind: Cell<Kind>,
    title: RefCell<String>,
    query: RefCell<String>,
    sort: Cell<Option<SortState>>,
    table: RefCell<Option<Table>>,
    tree_root: RefCell<Option<Node>>,
    open_paths: RefCell<HashSet<String>>,
    tree_lines: RefCell<Vec<TreeLine>>,
    table_view: RefCell<Option<ColumnView>>,
    tree_view: RefCell<Option<ListView>>,
    table_selection: RefCell<Option<SingleSelection>>,
    tree_selection: RefCell<Option<SingleSelection>>,
    table_store: RefCell<Option<gio::ListStore>>,
    tree_store: RefCell<Option<gio::ListStore>>,
    head_columns: RefCell<Vec<ColumnViewColumn>>,
    current_col: Cell<usize>,
    copy_cb: CopyCb,
    closed_cb: ClosedCb,
    weak: RefCell<Weak<LensView>>,
}

#[allow(dead_code)] // lens view: wired into the window in the next step
impl LensView {
    pub fn new() -> Rc<Self> {
        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("vaanam-lens");
        root.set_halign(Align::Center);
        root.set_valign(Align::Center);
        root.set_visible(false);
        root.set_size_request(PANEL_MAX_W, PANEL_MAX_H);
        crate::a11y::part(&root, gtk4::AccessibleRole::Dialog, "Lens: the last output as a table");

        let top = GtkBox::new(Orientation::Horizontal, 12);
        top.set_hexpand(true);
        top.set_valign(Align::Center);

        let title_label = Label::new(None);
        title_label.add_css_class("vaanam-lens-title");
        title_label.set_xalign(0.0);
        title_label.set_hexpand(true);
        title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        top.append(&title_label);

        let count_label = Label::new(None);
        count_label.add_css_class("vaanam-lens-count");
        count_label.set_xalign(1.0);
        crate::a11y::role(&count_label, gtk4::AccessibleRole::Status);
        top.append(&count_label);

        root.append(&top);

        let filter = Entry::new();
        filter.add_css_class("vaanam-lens-filter");
        filter.set_placeholder_text(Some("Filter: word, column:word, cpu:>5"));
        filter.set_hexpand(true);
        filter.set_has_frame(false);
        crate::a11y::name(&filter, "Filter the rows");
        root.append(&filter);

        let content = GtkBox::new(Orientation::Vertical, 0);
        content.set_hexpand(true);
        content.set_vexpand(true);
        content.add_css_class("vaanam-lens-content");
        root.append(&content);

        let footer = GtkBox::new(Orientation::Horizontal, 8);
        footer.set_hexpand(true);
        footer.set_valign(Align::Center);

        let notes_label = Label::new(None);
        notes_label.add_css_class("vaanam-lens-notes");
        notes_label.set_xalign(1.0);
        notes_label.set_hexpand(true);
        notes_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        footer.append(&notes_label);

        root.append(&footer);

        let css = gtk4::CssProvider::new();
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let view = Rc::new_cyclic(|weak: &Weak<LensView>| LensView {
            root,
            title_label,
            count_label,
            filter,
            content,
            footer,
            notes_label,
            css,
            accent: RefCell::new("#7fe0c0".to_string()),
            font: RefCell::new("Ubuntu Mono".to_string()),
            open: Cell::new(false),
            kind: Cell::new(Kind::Table),
            title: RefCell::new(String::new()),
            query: RefCell::new(String::new()),
            sort: Cell::new(None),
            table: RefCell::new(None),
            tree_root: RefCell::new(None),
            open_paths: RefCell::new(HashSet::new()),
            tree_lines: RefCell::new(Vec::new()),
            table_view: RefCell::new(None),
            tree_view: RefCell::new(None),
            table_selection: RefCell::new(None),
            tree_selection: RefCell::new(None),
            table_store: RefCell::new(None),
            tree_store: RefCell::new(None),
            head_columns: RefCell::new(Vec::new()),
            current_col: Cell::new(0),
            copy_cb: Rc::new(RefCell::new(None)),
            closed_cb: Rc::new(RefCell::new(None)),
            weak: RefCell::new(weak.clone()),
        });

        view.apply_css();
        view.wire_filter();
        view.wire_keys();

        view
    }

    pub fn widget(&self) -> &GtkBox {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn open(
        self: &Rc<Self>,
        title: &str,
        view: View,
        win_w: i32,
        win_h: i32,
    ) {
        let w = PANEL_MAX_W.min((win_w - 60).max(320));
        // As high as its rows, not a big empty box.
        let lines = match &view {
            View::Table(t) => t.rows.len() as i32,
            View::Tree(_) => i32::MAX / 100,
        };
        let h = PANEL_MAX_H.min((win_h - 70).max(240)).min(190 + lines.min(500) * 40);
        self.root.set_size_request(w, h);
        self.root.set_visible(true);
        self.open.set(true);

        *self.title.borrow_mut() = title.to_string();
        *self.query.borrow_mut() = String::new();
        self.sort.set(None);
        self.current_col.set(0);

        self.filter.set_text("");
        self.title_label.set_text(&format!("\u{276f} {}", title));

        self.clear_content();
        self.head_columns.borrow_mut().clear();

        match view {
            View::Table(t) => {
                self.kind.set(Kind::Table);
                *self.table.borrow_mut() = Some(t);
                *self.tree_root.borrow_mut() = None;
                self.build_table();
            }
            View::Tree(n) => {
                self.kind.set(Kind::Tree);
                *self.table.borrow_mut() = None;
                *self.tree_root.borrow_mut() = Some(n);
                self.open_paths.borrow_mut().clear();
                self.build_tree();
            }
        }

        self.filter.grab_focus();
    }

    pub fn close(&self) {
        if !self.open.get() {
            return;
        }
        self.open.set(false);
        self.root.set_visible(false);
        self.clear_content();
        let cb = self.closed_cb.borrow().clone();
        if let Some(f) = cb {
            f();
        }
    }

    pub fn key(&self, name: &str) -> bool {
        match name {
            "Esc" => {
                if !self.query.borrow().is_empty() {
                    self.set_query("");
                } else {
                    self.close();
                }
                true
            }
            "Up" => {
                self.move_selection(-1);
                true
            }
            "Down" => {
                self.move_selection(1);
                true
            }
            "PageUp" => {
                self.move_selection(-(PAGE_STEP as i32));
                true
            }
            "PageDown" => {
                self.move_selection(PAGE_STEP as i32);
                true
            }
            "Enter" | "Space" => self.activate_selected(),
            "c" => {
                if self.kind.get() == Kind::Table {
                    self.copy_selected_row()
                } else {
                    false
                }
            }
            "Left" => {
                if self.kind.get() == Kind::Tree {
                    self.tree_move_horizontal(-1);
                    true
                } else {
                    self.table_move_col(-1)
                }
            }
            "Right" => {
                if self.kind.get() == Kind::Tree {
                    self.tree_move_horizontal(1);
                    true
                } else {
                    self.table_move_col(1)
                }
            }
            _ => false,
        }
    }

    pub fn set_query(&self, q: &str) {
        *self.query.borrow_mut() = q.to_string();
        self.filter.set_text(q);
        self.refresh();
    }

    pub fn sort_by(&self, col: usize) {
        let kind = match self.kind.get() {
            Kind::Table => {
                let t = self.table.borrow();
                match t.as_ref() {
                    Some(t) => t.kinds.get(col).copied().unwrap_or(Col::Text),
                    None => return,
                }
            }
            Kind::Tree => return,
        };
        let next = cycle_sort(self.sort.get(), col, kind);
        self.sort.set(next);
        self.update_heads();
        self.refresh();
    }

    pub fn set_colors(&self, accent: &str, font: &str) {
        *self.accent.borrow_mut() = accent.to_string();
        *self.font.borrow_mut() = font.to_string();
        self.apply_css();
        self.refresh();
    }

    pub fn connect_copy<F: Fn(&str, &str) + 'static>(&self, f: F) {
        *self.copy_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn connect_closed<F: Fn() + 'static>(&self, f: F) {
        *self.closed_cb.borrow_mut() = Some(Rc::new(f));
    }

    pub fn state_line(&self) -> String {
        let kind = match self.kind.get() {
            Kind::Table => "table",
            Kind::Tree => "tree",
        };
        let (rows, shown, cols) = match self.kind.get() {
            Kind::Table => {
                let t = self.table.borrow();
                match t.as_ref() {
                    Some(t) => {
                        let shown = compute_shown(t, &self.query.borrow(), self.sort.get()).len();
                        (t.rows.len(), shown, t.head.len())
                    }
                    None => (0, 0, 0),
                }
            }
            Kind::Tree => {
                let lines = self.tree_lines.borrow();
                (lines.len(), lines.len(), 0)
            }
        };
        state_line_parts(
            self.open.get(),
            kind,
            rows,
            shown,
            cols,
            &sort_name(self.sort.get()),
            &self.query.borrow(),
        )
    }

    // -----------------------------------------------------------------------
    // CSS
    // -----------------------------------------------------------------------

    fn apply_css(&self) {
        let accent = self.accent.borrow().clone();
        let font = css_escape(&self.font.borrow());
        let css = format!(
            ".vaanam-lens {{ background-image: none; background-color: rgba(11,14,24,0.985); border: 1px solid rgba(255,255,255,0.14); border-radius: 18px; padding: 14px; box-shadow: 0 18px 60px rgba(0,0,0,0.60), 0 0 0 4000px rgba(3,5,10,0.52); }}\n\
             .vaanam-lens-title {{ font-family: \"{}\"; font-size: 13px; color: rgba(255,255,255,0.90); }}\n\
             .vaanam-lens-count {{ font-family: \"{}\"; font-size: 11px; color: rgba(255,255,255,0.55); }}\n\
             .vaanam-lens-filter {{ background-image: none; background-color: rgba(255,255,255,0.06); border-radius: 9px; padding: 7px 10px; font-size: 12px; color: rgba(255,255,255,0.90); border: none; outline: none; }}\n\
             .vaanam-lens columnview, .vaanam-lens listview, .vaanam-lens columnview > header > button {{ background-image: none; background-color: transparent; }}\n\
             .vaanam-lens columnview > header > button {{ color: {}; font-size: 11px; border: none; border-bottom: 1px solid rgba(255,255,255,0.10); box-shadow: none; }}\n\
             .vaanam-lens-content {{ margin-top: 4px; }}\n\
             .vaanam-lens-notes {{ font-size: 11px; color: rgba(255,255,255,0.45); }}\n\
             .vaanam-lens-cell {{ font-family: \"{}\"; font-size: 12.5px; color: rgba(255,255,255,0.88); padding: 0 6px; }}\n\
             .vaanam-lens-cell-num {{ font-feature-settings: \"tnum\"; }}\n\
             .vaanam-lens-row {{ min-height: {}px; }}\n\
             .vaanam-lens-row:hover {{ background-image: none; background-color: rgba(255,255,255,0.04); }}\n\
             .vaanam-lens-row:selected {{ background-image: none; background-color: {}; }}\n\
             .vaanam-lens-tree-row {{ min-height: {}px; padding: 0 6px; }}\n\
             .vaanam-lens-tree-row:hover {{ background-image: none; background-color: rgba(255,255,255,0.04); }}\n\
             .vaanam-lens-tree-row:selected {{ background-image: none; background-color: {}; }}\n\
             .vaanam-lens-tree-key {{ font-family: \"{}\"; font-size: 12.5px; color: {}; }}\n\
             .vaanam-lens-tree-val {{ font-family: \"{}\"; font-size: 12.5px; color: rgba(255,255,255,0.88); }}\n\
             .vaanam-lens-tree-num {{ font-family: \"{}\"; font-size: 12.5px; color: #9fd0ff; }}\n\
             .vaanam-lens-tree-bool {{ font-family: \"{}\"; font-size: 12.5px; color: #ffcf8a; }}\n\
             .vaanam-lens-tree-null {{ font-family: \"{}\"; font-size: 12.5px; color: rgba(255,255,255,0.45); }}\n\
             .vaanam-lens-tree-str {{ font-family: \"{}\"; font-size: 12.5px; color: #b8f0c8; }}\n\
             .vaanam-lens-tree-path {{ font-family: \"{}\"; font-size: 11px; color: rgba(255,255,255,0.40); }}\n\
             .vaanam-lens-btn {{ background-image: none; background-color: rgba(255,255,255,0.06); border: none; border-radius: 8px; padding: 5px 10px; font-size: 11px; color: rgba(255,255,255,0.75); box-shadow: none; }}\n\
             .vaanam-lens-btn:hover {{ background-image: none; background-color: rgba(255,255,255,0.12); }}\n\
             .vaanam-lens-bar {{ min-height: 3px; }}\n\
             .vaanam-lens-bar trough {{ background-image: none; background-color: rgba(255,255,255,0.07); border: none; box-shadow: none; padding: 0; border-radius: 2px; min-height: 3px; }}\n\
             .vaanam-lens-bar block.empty {{ background-image: none; background-color: transparent; border: none; box-shadow: none; }}\n\
             .vaanam-lens-bar block.filled, .vaanam-lens-bar block.low, .vaanam-lens-bar block.high, .vaanam-lens-bar block.full {{ background-image: none; background-color: {}; border: none; box-shadow: none; border-radius: 2px; min-height: 3px; }}\n",
            font,
            font,
            accent,
            font,
            ROW_H,
            accent_rgba(&accent, 0.16),
            ROW_H,
            accent_rgba(&accent, 0.16),
            font,
            accent,
            font,
            font,
            font,
            font,
            font,
            font,
            accent_rgba(&accent, 0.75)
        );
        crate::omarchy::style(&self.css, &css);
    }

    // -----------------------------------------------------------------------
    // Wiring
    // -----------------------------------------------------------------------

    fn wire_filter(&self) {
        let weak = self.weak.borrow().clone();
        self.filter.connect_changed(move |e| {
 crate::crash::guard("changed", || {
            if let Some(view) = weak.upgrade() {
                let text = e.text().to_string();
                *view.query.borrow_mut() = text;
                view.refresh();
                let count = view.count_label.text().to_string();
                crate::a11y::say(&view.count_label, &count, false);
            }
        });
});
    }

    fn wire_keys(&self) {
        let weak = self.weak.borrow().clone();
        let key_ctl = gtk4::EventControllerKey::new();
        key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        key_ctl.connect_key_pressed(move |_c, keyval, _keycode, mods| crate::crash::guard("key_pressed", || {
            let view = match weak.upgrade() {
                Some(v) => v,
                None => return glib::Propagation::Proceed,
            };
            let ctrl = mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK);
            if ctrl && (keyval == gtk4::gdk::Key::c || keyval == gtk4::gdk::Key::C) {
                if view.copy_selected_row() {
                    return glib::Propagation::Stop;
                }
                return glib::Propagation::Proceed;
            }
            if mods.contains(gtk4::gdk::ModifierType::ALT_MASK) {
                if let Some(ch) = keyval.to_unicode() {
                    if ('1'..='9').contains(&ch) {
                        let col = (ch as u8 - b'1') as usize;
                        view.sort_by(col);
                        let head = view
                            .table
                            .borrow()
                            .as_ref()
                            .and_then(|t| t.head.get(col).cloned())
                            .unwrap_or_default();
                        crate::a11y::say(&view.root, &format!("Sorted by {}", head), false);
                        return glib::Propagation::Stop;
                    }
                }
            }
            let name = match keyval {
                gtk4::gdk::Key::Escape => "Esc",
                gtk4::gdk::Key::Up => "Up",
                gtk4::gdk::Key::Down => "Down",
                gtk4::gdk::Key::Page_Up => "PageUp",
                gtk4::gdk::Key::Page_Down => "PageDown",
                gtk4::gdk::Key::Return
                | gtk4::gdk::Key::KP_Enter
                | gtk4::gdk::Key::ISO_Enter => "Enter",
                gtk4::gdk::Key::Left => "Left",
                gtk4::gdk::Key::Right => "Right",
                gtk4::gdk::Key::space => "Space",
                gtk4::gdk::Key::c | gtk4::gdk::Key::C => "c",
                _ => return glib::Propagation::Proceed,
            };
            if view.filter.has_focus() && (name == "Left" || name == "Right" || name == "Space" || name == "c") {
                return glib::Propagation::Proceed;
            }
            if (name == "Space" || name == "c") && !view.content_has_focus() {
                return glib::Propagation::Proceed;
            }
            if view.key(name) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }).unwrap_or(glib::Propagation::Proceed));
        self.root.add_controller(key_ctl);
    }

    fn content_has_focus(&self) -> bool {
        match self.kind.get() {
            Kind::Table => self
                .table_view
                .borrow()
                .as_ref()
                .map(|v| v.has_focus())
                .unwrap_or(false),
            Kind::Tree => self
                .tree_view
                .borrow()
                .as_ref()
                .map(|v| v.has_focus())
                .unwrap_or(false),
        }
    }

    // -----------------------------------------------------------------------
    // Content
    // -----------------------------------------------------------------------

    fn clear_content(&self) {
        while let Some(child) = self.content.first_child() {
            self.content.remove(&child);
        }
        *self.table_view.borrow_mut() = None;
        *self.tree_view.borrow_mut() = None;
        *self.table_selection.borrow_mut() = None;
        *self.tree_selection.borrow_mut() = None;
        *self.table_store.borrow_mut() = None;
        *self.tree_store.borrow_mut() = None;
        self.head_columns.borrow_mut().clear();
        while let Some(child) = self.footer.first_child() {
            if child.downcast_ref::<Label>().is_none() {
                self.footer.remove(&child);
            } else {
                break;
            }
        }
    }

    fn build_table(&self) {
        let table = match self.table.borrow().clone() {
            Some(t) => t,
            None => return,
        };
        let store = gio::ListStore::new::<gtk4::StringObject>();
        let selection = SingleSelection::new(Some(store.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);

        let view = ColumnView::new(Some(selection.clone()));
        view.add_css_class("vaanam-lens-table");
        view.set_hexpand(true);
        view.set_vexpand(true);
        crate::a11y::name(&view, "Rows");
        crate::a11y::note(
            &view,
            "Arrow keys choose a cell, Enter copies it, C copies the row, Alt+1 to 9 sorts by a column.",
        );

        let mut headers = Vec::new();
        for (ci, head) in table.head.iter().enumerate() {
            let factory = SignalListItemFactory::new();
            let weak = self.weak.borrow().clone();
            let col_idx = ci;
            factory.connect_setup(move |_, item| {
 crate::crash::guard("setup", || {
                let list_item = match item.downcast_ref::<ListItem>() {
                    Some(li) => li.clone(),
                    None => return,
                };
                let cell = GtkBox::new(Orientation::Vertical, 0);
                cell.add_css_class("vaanam-lens-cell");
                cell.set_hexpand(true);
                cell.set_valign(Align::Center);
                crate::a11y::role(&cell, gtk4::AccessibleRole::Presentation);
                crate::a11y::way(&cell, "Enter");
                let label = Label::new(None);
                label.set_xalign(0.0);
                label.set_hexpand(true);
                label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                cell.append(&label);
                let bar = gtk4::LevelBar::new();
                bar.add_css_class("vaanam-lens-bar");
                bar.set_min_value(0.0);
                bar.set_max_value(1.0);
                bar.set_value(0.0);
                bar.set_size_request(-1, 3);
                bar.set_visible(false);
                cell.append(&bar);
                list_item.set_child(Some(&cell));

                let weak_c = weak.clone();
                let gesture = gtk4::GestureClick::new();
                gesture.connect_released(move |_g, _n, _x, _y| {
 crate::crash::guard("released", || {
                    if let Some(view) = weak_c.upgrade() {
                        let pos = list_item.position();
                        view.copy_cell_at(pos as usize, col_idx);
                    }
                });
});
                cell.add_controller(gesture);
            });
});

            let weak_b = self.weak.borrow().clone();
            let col_b = ci;
            factory.connect_bind(move |_, item| {
 crate::crash::guard("bind", || {
                let list_item = match item.downcast_ref::<ListItem>() {
                    Some(li) => li,
                    None => return,
                };
                let cell = match list_item.child() {
                    Some(w) => w,
                    None => return,
                };
                let label = match cell.first_child().and_then(|w| w.downcast::<Label>().ok()) {
                    Some(l) => l,
                    None => return,
                };
                let bar = cell
                    .first_child()
                    .and_then(|w| w.next_sibling())
                    .and_then(|w| w.downcast::<gtk4::LevelBar>().ok());
                let row_idx = match list_item.item().and_then(|o| o.downcast::<gtk4::StringObject>().ok()) {
                    Some(so) => so.string().parse::<usize>().unwrap_or(0),
                    None => 0,
                };
                let view = match weak_b.upgrade() {
                    Some(v) => v,
                    None => return,
                };
                let (text, kind, share) = {
                    let t = view.table.borrow();
                    match t.as_ref() {
                        Some(t) => {
                            let text = cell_text(t, row_idx, col_b);
                            let kind = t.kinds.get(col_b).copied().unwrap_or(Col::Text);
                            let share = if kind == Col::Percent || kind == Col::Size {
                                let max = column_max(t, col_b);
                                if max > 0.0 {
                                    let v = match kind {
                                        Col::Percent => parse_percent_share(&text),
                                        Col::Size => parse_size_share(&text),
                                        _ => None,
                                    };
                                    v.map(|x| (x / max).clamp(0.0, 1.0)).unwrap_or(0.0)
                                } else {
                                    0.0
                                }
                            } else {
                                0.0
                            };
                            (text, kind, share)
                        }
                        None => (String::new(), Col::Text, 0.0),
                    }
                };
                label.set_text(&text);
                label.set_tooltip_text(Some(&text));
                if kind == Col::Number || kind == Col::Size || kind == Col::Percent {
                    label.set_xalign(1.0);
                    label.add_css_class("vaanam-lens-cell-num");
                } else {
                    label.set_xalign(0.0);
                    label.remove_css_class("vaanam-lens-cell-num");
                }
                if let Some(bar) = bar {
                    if kind == Col::Percent || kind == Col::Size {
                        bar.set_visible(true);
                        bar.set_value(share);
                    } else {
                        bar.set_visible(false);
                    }
                }
            });
});

            let column = ColumnViewColumn::new(None::<&str>, Some(factory));
            column.set_resizable(true);
            column.set_expand(true);
            column.set_title(Some(head));
            view.append_column(&column);
            headers.push(column);
        }
        self.wire_heads(&view, &table.kinds);
        *self.head_columns.borrow_mut() = headers;

        let scroller = ScrolledWindow::new();
        scroller.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
        scroller.set_hexpand(true);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&view));
        self.content.append(&scroller);

        *self.table_view.borrow_mut() = Some(view);
        *self.table_selection.borrow_mut() = Some(selection);
        *self.table_store.borrow_mut() = Some(store);

        self.build_footer_buttons();
        self.refresh();
    }

    fn build_tree(&self) {
        let store = gio::ListStore::new::<gtk4::StringObject>();
        let selection = SingleSelection::new(Some(store.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);

        let factory = SignalListItemFactory::new();
        let weak = self.weak.borrow().clone();
        factory.connect_setup(move |_, item| {
 crate::crash::guard("setup", || {
            let list_item = match item.downcast_ref::<ListItem>() {
                Some(li) => li.clone(),
                None => return,
            };
            let row = GtkBox::new(Orientation::Horizontal, 4);
            row.add_css_class("vaanam-lens-tree-row");
            row.set_hexpand(true);
            row.set_valign(Align::Center);
            let indent = GtkBox::new(Orientation::Horizontal, 0);
            let sign = Label::new(None);
            sign.set_size_request(16, -1);
            sign.set_xalign(0.5);
            let key = Label::new(None);
            key.add_css_class("vaanam-lens-tree-key");
            key.set_xalign(0.0);
            let val = Label::new(None);
            val.add_css_class("vaanam-lens-tree-val");
            val.set_xalign(0.0);
            val.set_hexpand(true);
            val.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            row.append(&indent);
            row.append(&sign);
            row.append(&key);
            row.append(&val);
            list_item.set_child(Some(&row));

            let weak_c = weak.clone();
            // Weak: the item holds the row, the row holds the gesture.
            let list_item = list_item.downgrade();
            let gesture = gtk4::GestureClick::new();
            gesture.connect_released(move |_g, _n, _x, _y| {
 crate::crash::guard("released", || {
                if let (Some(view), Some(list_item)) = (weak_c.upgrade(), list_item.upgrade()) {
                    let pos = list_item.position() as usize;
                    view.tree_click(pos);
                }
            });
});
            row.add_controller(gesture);
        });
});

        let weak_b = self.weak.borrow().clone();
        factory.connect_bind(move |_, item| {
 crate::crash::guard("bind", || {
            let list_item = match item.downcast_ref::<ListItem>() {
                Some(li) => li,
                None => return,
            };
            let row = match list_item.child() {
                Some(w) => w,
                None => return,
            };
            let indent = match row.first_child().and_then(|w| w.downcast::<GtkBox>().ok()) {
                Some(w) => w,
                None => return,
            };
            let sign = match indent.next_sibling().and_then(|w| w.downcast::<Label>().ok()) {
                Some(w) => w,
                None => return,
            };
            let key = match sign.next_sibling().and_then(|w| w.downcast::<Label>().ok()) {
                Some(w) => w,
                None => return,
            };
            let val = match key.next_sibling().and_then(|w| w.downcast::<Label>().ok()) {
                Some(w) => w,
                None => return,
            };
            let line_idx = match list_item.item().and_then(|o| o.downcast::<gtk4::StringObject>().ok()) {
                Some(so) => so.string().parse::<usize>().unwrap_or(0),
                None => 0,
            };
            let view = match weak_b.upgrade() {
                Some(v) => v,
                None => return,
            };
            let line = {
                let lines = view.tree_lines.borrow();
                lines.get(line_idx).cloned()
            };
            let line = match line {
                Some(l) => l,
                None => return,
            };
            indent.set_size_request((line.depth as i32) * TREE_INDENT, -1);
            if line.has_children {
                sign.set_text(if line.open { "\u{25be}" } else { "\u{25b8}" });
            } else {
                sign.set_text("");
            }
            key.set_text(&line.key);
            let shown = display_value(&line.value);
            val.set_text(&shown);
            val.set_tooltip_text(Some(&line.path));
            val.remove_css_class("vaanam-lens-tree-num");
            val.remove_css_class("vaanam-lens-tree-bool");
            val.remove_css_class("vaanam-lens-tree-null");
            val.remove_css_class("vaanam-lens-tree-str");
            match value_kind(&line.value) {
                ValueKind::Number => val.add_css_class("vaanam-lens-tree-num"),
                ValueKind::Bool => val.add_css_class("vaanam-lens-tree-bool"),
                ValueKind::Null => val.add_css_class("vaanam-lens-tree-null"),
                ValueKind::String => val.add_css_class("vaanam-lens-tree-str"),
                ValueKind::Container => val.add_css_class("vaanam-lens-tree-str"),
            }
        });
});

        let list = ListView::new(Some(selection.clone()), Some(factory));
        list.add_css_class("vaanam-lens-tree");
        list.set_hexpand(true);
        list.set_vexpand(true);
        crate::a11y::name(&list, "Rows");

        let scroller = ScrolledWindow::new();
        scroller.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
        scroller.set_hexpand(true);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&list));
        self.content.append(&scroller);

        *self.tree_view.borrow_mut() = Some(list);
        *self.tree_selection.borrow_mut() = Some(selection);
        *self.tree_store.borrow_mut() = Some(store);

        self.build_footer_buttons();
        self.refresh();
    }

    fn build_footer_buttons(&self) {
        let mut child = self.footer.first_child();
        while let Some(w) = child {
            let next = w.next_sibling();
            if w.downcast_ref::<Label>().is_none() {
                self.footer.remove(&w);
            }
            child = next;
        }
        let weak = self.weak.borrow().clone();
        for (label, kind) in [("CSV", "csv"), ("Markdown", "md"), ("JSON", "json")] {
            let btn = Button::new();
            btn.add_css_class("vaanam-lens-btn");
            btn.set_label(label);
            crate::a11y::name(&btn, &format!("Copy as {}", label));
            let weak_c = weak.clone();
            let kind_s = kind.to_string();
            btn.connect_clicked(move |_| {
 crate::crash::guard("clicked", || {
                if let Some(view) = weak_c.upgrade() {
                    view.export(kind_s.as_str());
                }
            });
});
            self.footer.append(&btn);
        }
    }

    // -----------------------------------------------------------------------
    // Refresh
    // -----------------------------------------------------------------------

    fn refresh(&self) {
        match self.kind.get() {
            Kind::Table => self.refresh_table(),
            Kind::Tree => self.refresh_tree(),
        }
    }

    fn refresh_table(&self) {
        let table = match self.table.borrow().clone() {
            Some(t) => t,
            None => return,
        };
        let query = self.query.borrow().clone();
        let sort = self.sort.get();
        let shown = compute_shown(&table, &query, sort);
        let store = match self.table_store.borrow().clone() {
            Some(s) => s,
            None => return,
        };
        store.remove_all();
        for &ri in &shown {
            store.append(&gtk4::StringObject::new(&ri.to_string()));
        }
        let total = table.rows.len();
        let count_text = if shown.len() == total {
            format!("{} rows", total)
        } else {
            format!("{} of {}", shown.len(), total)
        };
        self.count_label.set_text(&count_text);
        let notes = table.notes.join("  ");
        self.notes_label.set_text(&notes);
        self.update_heads();
    }

    fn refresh_tree(&self) {
        let root = match self.tree_root.borrow().clone() {
            Some(n) => n,
            None => return,
        };
        let query = self.query.borrow().clone();
        let open_paths = self.open_paths.borrow().clone();
        let flat = if query.trim().is_empty() {
            lens::flatten(&root, &|p| open_paths.contains(p), MAX_TREE_LINES)
        } else {
            lens::flatten(&root, &|_| true, MAX_TREE_LINES)
        };
        let mut lines = tree_lines_from_flat(&flat, &open_paths);
        if !query.trim().is_empty() {
            lines = filter_tree_lines(&lines, &query);
        }
        let total = lines.len();
        *self.tree_lines.borrow_mut() = lines.clone();
        let store = match self.tree_store.borrow().clone() {
            Some(s) => s,
            None => return,
        };
        store.remove_all();
        for i in 0..lines.len() {
            store.append(&gtk4::StringObject::new(&i.to_string()));
        }
        let count_text = if query.trim().is_empty() {
            format!("{} lines", total)
        } else {
            format!("{} of {}", total, total)
        };
        self.count_label.set_text(&count_text);
        self.notes_label.set_text("");
    }

    /// A click on a column head sorts by it. The heads are the children of the first child of
    /// the column view, in the order of the columns.
    fn wire_heads(&self, view: &ColumnView, kinds: &[Col]) {
        let mut head = view.first_child().and_then(|row| row.first_child());
        let mut i = 0;
        while let Some(w) = head {
            head = w.next_sibling();
            w.set_cursor_from_name(Some("pointer"));
            if matches!(kinds.get(i), Some(Col::Number | Col::Size | Col::Percent)) {
                if let Some(inner) = w.first_child() {
                    inner.set_halign(Align::End);
                }
            }
            i += 1;
        }
        // The column view keeps the clicks on its heads for itself, so listen on the view.
        // The edges of a head stay free for the resize handles.
        let click = gtk4::GestureClick::new();
        click.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let weak = self.weak.borrow().clone();
        click.connect_pressed(move |g, _, x, y| {
 crate::crash::guard("pressed", || {
            let Some(list) = g.widget() else {
                return;
            };
            let mut head = list.first_child().and_then(|row| row.first_child());
            let mut i = 0;
            while let Some(w) = head {
                if let Some(r) = w.compute_bounds(&list) {
                    let (l, t) = (r.x() as f64, r.y() as f64);
                    let (rt, b) = (l + r.width() as f64, t + r.height() as f64);
                    if y >= t && y < b && x > l + 7.0 && x < rt - 7.0 {
                        if let Some(v) = weak.upgrade() {
                            v.sort_by(i);
                        }
                        return;
                    }
                }
                head = w.next_sibling();
                i += 1;
            }
        });
});
        view.add_controller(click);
    }

    fn update_heads(&self) {
        let columns = self.head_columns.borrow();
        let sort = self.sort.get();
        for (i, column) in columns.iter().enumerate() {
            let base = match self.table.borrow().as_ref() {
                Some(t) => t.head.get(i).cloned().unwrap_or_default(),
                None => String::new(),
            };
            let sign = match sort {
                Some(s) if s.col == i => match s.dir {
                    SortDir::Down => " \u{25bc}",
                    SortDir::Up => " \u{25b2}",
                },
                _ => "",
            };
            column.set_title(Some(&format!("{}{}", base, sign)));
        }
    }

    // -----------------------------------------------------------------------
    // Selection and actions
    // -----------------------------------------------------------------------

    fn move_selection(&self, delta: i32) {
        let selection = match self.kind.get() {
            Kind::Table => self.table_selection.borrow().clone(),
            Kind::Tree => self.tree_selection.borrow().clone(),
        };
        let selection = match selection {
            Some(s) => s,
            None => return,
        };
        let n = selection.n_items();
        if n == 0 {
            return;
        }
        let cur = selection.selected();
        let next = if cur == gtk4::INVALID_LIST_POSITION {
            if delta >= 0 {
                0
            } else {
                n - 1
            }
        } else {
            let v = cur as i64 + delta as i64;
            v.rem_euclid(n as i64) as u32
        };
        selection.set_selected(next);
    }

    fn activate_selected(&self) -> bool {
        match self.kind.get() {
            Kind::Table => {
                let row_idx = match self.selected_row_idx() {
                    Some(r) => r,
                    None => return false,
                };
                let col = self.current_col.get();
                let text = {
                    let t = self.table.borrow();
                    match t.as_ref() {
                        Some(t) => cell_text(t, row_idx, col),
                        None => return false,
                    }
                };
                self.emit_copy(&text, "CELL");
                true
            }
            Kind::Tree => {
                let selection = match self.tree_selection.borrow().clone() {
                    Some(s) => s,
                    None => return false,
                };
                let pos = selection.selected();
                if pos == gtk4::INVALID_LIST_POSITION {
                    return false;
                }
                self.tree_click(pos as usize);
                true
            }
        }
    }

    fn selected_row_idx(&self) -> Option<usize> {
        let selection = self.table_selection.borrow().clone()?;
        let pos = selection.selected();
        if pos == gtk4::INVALID_LIST_POSITION {
            return None;
        }
        let store = self.table_store.borrow().clone()?;
        let so = store.item(pos)?.downcast::<gtk4::StringObject>().ok()?;
        so.string().parse::<usize>().ok()
    }

    fn table_move_col(&self, delta: i32) -> bool {
        if self.kind.get() != Kind::Table {
            return false;
        }
        let cols = match self.table.borrow().as_ref() {
            Some(t) => t.head.len(),
            None => return false,
        };
        if cols == 0 {
            return false;
        }
        let cur = self.current_col.get().min(cols - 1);
        let next = if delta < 0 {
            cur.saturating_sub(1)
        } else {
            (cur + 1).min(cols - 1)
        };
        self.current_col.set(next);
        let row_idx = self.selected_row_idx();
        let (head, text) = {
            let t = self.table.borrow();
            match t.as_ref() {
                Some(t) => {
                    let head = t.head.get(next).cloned().unwrap_or_default();
                    let text = match row_idx {
                        Some(r) => cell_text(t, r, next),
                        None => String::new(),
                    };
                    (head, text)
                }
                None => (String::new(), String::new()),
            }
        };
        let msg = if text.is_empty() {
            head
        } else {
            format!("{}, {}", head, text)
        };
        crate::a11y::say(&self.root, &msg, false);
        true
    }

    fn copy_selected_row(&self) -> bool {
        if self.kind.get() != Kind::Table {
            return false;
        }
        let row_idx = match self.selected_row_idx() {
            Some(r) => r,
            None => return false,
        };
        let text = {
            let t = self.table.borrow();
            match t.as_ref() {
                Some(t) => row_tsv(t, row_idx),
                None => return false,
            }
        };
        self.emit_copy(&text, "ROW");
        true
    }

    fn copy_cell_at(&self, row_idx: usize, col: usize) {
        self.current_col.set(col);
        let text = {
            let t = self.table.borrow();
            match t.as_ref() {
                Some(t) => cell_text(t, row_idx, col),
                None => return,
            }
        };
        self.emit_copy(&text, "CELL");
    }

    fn tree_click(&self, pos: usize) {
        let store = match self.tree_store.borrow().clone() {
            Some(s) => s,
            None => return,
        };
        let line_idx = match store
            .item(pos as u32)
            .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
        {
            Some(so) => so.string().parse::<usize>().unwrap_or(0),
            None => return,
        };
        let line = {
            let lines = self.tree_lines.borrow();
            lines.get(line_idx).cloned()
        };
        let line = match line {
            Some(l) => l,
            None => return,
        };
        if line.has_children {
            self.toggle_tree_path(&line.path);
        } else {
            self.emit_copy(&tree_line_copy_value(&line), "VALUE");
        }
    }

    fn toggle_tree_path(&self, path: &str) {
        {
            let mut open = self.open_paths.borrow_mut();
            if open.contains(path) {
                open.remove(path);
            } else {
                open.insert(path.to_string());
            }
        }
        self.refresh_tree();
    }

    fn tree_move_horizontal(&self, dir: i32) {
        let selection = match self.tree_selection.borrow().clone() {
            Some(s) => s,
            None => return,
        };
        let pos = selection.selected();
        if pos == gtk4::INVALID_LIST_POSITION {
            return;
        }
        let store = match self.tree_store.borrow().clone() {
            Some(s) => s,
            None => return,
        };
        let line_idx = match store
            .item(pos)
            .and_then(|o| o.downcast::<gtk4::StringObject>().ok())
        {
            Some(so) => so.string().parse::<usize>().unwrap_or(0),
            None => return,
        };
        let line = {
            let lines = self.tree_lines.borrow();
            lines.get(line_idx).cloned()
        };
        let line = match line {
            Some(l) => l,
            None => return,
        };
        if dir > 0 {
            if line.has_children && !line.open {
                self.toggle_tree_path(&line.path);
            }
        } else if line.has_children && line.open {
            self.toggle_tree_path(&line.path);
        }
    }

    fn export(&self, kind: &str) {
        if self.kind.get() != Kind::Table {
            return;
        }
        let table = match self.table.borrow().clone() {
            Some(t) => t,
            None => return,
        };
        let query = self.query.borrow().clone();
        let sort = self.sort.get();
        let shown = compute_shown(&table, &query, sort);
        let text = match kind {
            "csv" => lens::to_csv(&table, &shown),
            "md" => lens::to_markdown(&table, &shown),
            "json" => lens::to_json(&table, &shown),
            _ => return,
        };
        self.emit_copy(&text, "EXPORT");
    }

    fn emit_copy(&self, text: &str, what: &str) {
        let cb = self.copy_cb.borrow().clone();
        if let Some(f) = cb {
            f(text, what);
        }
    }
}

fn accent_rgba(hex: &str, alpha: f32) -> String {
    let h = hex.trim().trim_start_matches('#');
    let parse = |s: &str| u8::from_str_radix(s, 16).unwrap_or(255);
    let (r, g, b) = match h.len() {
        6 => (parse(&h[0..2]), parse(&h[2..4]), parse(&h[4..6])),
        3 => {
            let r = parse(&h[0..1]);
            let g = parse(&h[1..2]);
            let b = parse(&h[2..3]);
            (r.saturating_mul(17), g.saturating_mul(17), b.saturating_mul(17))
        }
        _ => (255, 255, 255),
    };
    format!("rgba({},{},{},{:.2})", r, g, b, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(head: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            head: head.iter().map(|s| s.to_string()).collect(),
            kinds: vec![Col::Text; head.len()],
            rows: rows
                .iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
            notes: Vec::new(),
        }
    }

    #[test]
    fn cycle_sort_numeric_starts_down() {
        let s = cycle_sort(None, 2, Col::Number).unwrap();
        assert_eq!(s.col, 2);
        assert_eq!(s.dir, SortDir::Down);
        let s2 = cycle_sort(Some(s), 2, Col::Number).unwrap();
        assert_eq!(s2.dir, SortDir::Up);
        assert_eq!(cycle_sort(Some(s2), 2, Col::Number), None);
    }

    #[test]
    fn cycle_sort_text_starts_up() {
        let s = cycle_sort(None, 0, Col::Text).unwrap();
        assert_eq!(s.dir, SortDir::Up);
        let s2 = cycle_sort(Some(s), 0, Col::Text).unwrap();
        assert_eq!(s2.dir, SortDir::Down);
        assert_eq!(cycle_sort(Some(s2), 0, Col::Text), None);
    }

    #[test]
    fn cycle_sort_other_column_resets() {
        let s = SortState {
            col: 0,
            dir: SortDir::Up,
        };
        let s2 = cycle_sort(Some(s), 1, Col::Number).unwrap();
        assert_eq!(s2.col, 1);
        assert_eq!(s2.dir, SortDir::Down);
    }

    #[test]
    fn sort_name_formats() {
        assert_eq!(sort_name(None), "none");
        assert_eq!(
            sort_name(Some(SortState {
                col: 2,
                dir: SortDir::Down
            })),
            "2:down"
        );
        assert_eq!(
            sort_name(Some(SortState {
                col: 1,
                dir: SortDir::Up
            })),
            "1:up"
        );
    }

    #[test]
    fn compute_shown_filters_and_sorts() {
        let mut t = table(&["name", "n"], &[&["b", "2"], &["a", "10"], &["c", "1"]]);
        t.kinds = vec![Col::Text, Col::Number];
        let shown = compute_shown(&t, "", Some(SortState { col: 1, dir: SortDir::Down }));
        assert_eq!(shown, vec![1, 0, 2]);
        let shown = compute_shown(&t, "a", None);
        assert_eq!(shown, vec![1]);
    }

    #[test]
    fn parse_percent_share_works() {
        assert_eq!(parse_percent_share("42%"), Some(42.0));
        assert_eq!(parse_percent_share(" 7.5 % "), Some(7.5));
        assert_eq!(parse_percent_share("x"), None);
    }

    #[test]
    fn parse_size_share_works() {
        assert_eq!(parse_size_share("1K"), Some(1024.0));
        assert_eq!(parse_size_share("2.5M"), Some(2.5 * 1024.0 * 1024.0));
        assert_eq!(parse_size_share("bad"), None);
    }

    #[test]
    fn value_kind_classifies() {
        assert_eq!(value_kind("42"), ValueKind::Number);
        assert_eq!(value_kind("true"), ValueKind::Bool);
        assert_eq!(value_kind("null"), ValueKind::Null);
        assert_eq!(value_kind("[1 items]"), ValueKind::Container);
        assert_eq!(value_kind("hello"), ValueKind::String);
    }

    #[test]
    fn display_value_quotes_strings() {
        assert_eq!(display_value("hello"), "\"hello\"");
        assert_eq!(display_value("42"), "42");
        assert_eq!(display_value("true"), "true");
    }

    #[test]
    fn parent_path_handles_dots_and_brackets() {
        assert_eq!(parent_path(".a.b"), Some(".a".to_string()));
        assert_eq!(parent_path(".items[3]"), Some(".items".to_string()));
        assert_eq!(parent_path(".items[3].name"), Some(".items[3]".to_string()));
        assert_eq!(parent_path(".a"), Some(String::new()));
        assert_eq!(parent_path(""), None);
    }

    #[test]
    fn filter_tree_keeps_parents() {
        let lines = vec![
            TreeLine {
                depth: 0,
                key: "".to_string(),
                value: "{2 keys}".to_string(),
                path: "".to_string(),
                has_children: true,
                open: true,
            },
            TreeLine {
                depth: 1,
                key: "a".to_string(),
                value: "1".to_string(),
                path: ".a".to_string(),
                has_children: false,
                open: false,
            },
            TreeLine {
                depth: 1,
                key: "b".to_string(),
                value: "needle".to_string(),
                path: ".b".to_string(),
                has_children: false,
                open: false,
            },
        ];
        let out = filter_tree_lines(&lines, "needle");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].path, "");
        assert_eq!(out[1].path, ".b");
    }

    #[test]
    fn state_line_format() {
        let s = state_line_parts(true, "table", 42, 7, 11, "2:down", "root");
        assert_eq!(
            s,
            "LENS open=true kind=table rows=42 shown=7 cols=11 sort=2:down query=\"root\""
        );
    }

    #[test]
    fn row_tsv_joins_tabs() {
        let t = table(&["a", "b"], &[&["1", "2"]]);
        assert_eq!(row_tsv(&t, 0), "1\t2");
    }

    #[test]
    fn tree_line_copy_helpers() {
        let line = TreeLine {
            depth: 1,
            key: "k".to_string(),
            value: "v".to_string(),
            path: ".k".to_string(),
            has_children: false,
            open: false,
        };
        assert_eq!(tree_line_copy_value(&line), "\"v\"");
        assert_eq!(tree_line_copy_path(&line), ".k");
    }
}
