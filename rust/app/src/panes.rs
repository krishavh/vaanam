// Pane tree for one tab: model in crate::panetree, GTK 4 widgets here.
// Terminals and their widgets are moved, never recreated, so programs never restart.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{glib, pango, Orientation, Paned};
use vte4::prelude::*;

use crate::panetree::{self, Node};
pub use crate::panetree::Dir;
use crate::term::Term;

const PANE_MARGIN_TOP: i32 = 10;
const PANE_MARGIN_BOTTOM: i32 = 10;
const PANE_MARGIN_START: i32 = 14;
const PANE_MARGIN_END: i32 = 14;

fn ensure_divider_css() {
    thread_local! {
        static DONE: Cell<bool> = Cell::new(false);
    }
    DONE.with(|d| {
        if d.get() {
            return;
        }
        d.set(true);
        let provider = gtk4::CssProvider::new();
        crate::omarchy::style(
            &provider,
            "paned.vpane > separator { min-width: 1px; min-height: 1px; background-color: transparent; background-image: image(alpha(currentColor, 0.14)); background-repeat: no-repeat; background-position: center; } paned.vpane.horizontal > separator { background-size: 1px 100%; } paned.vpane.vertical > separator { background-size: 100% 1px; } .vpane-title { font-size: 11px; color: alpha(currentColor, 0.62); } .vpane-title-on { color: alpha(currentColor, 0.85); }",
        );
        if let Some(display) = gtk4::gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
}

fn apply_pane_margins(w: &impl IsA<gtk4::Widget>) {
    w.set_margin_top(PANE_MARGIN_TOP);
    w.set_margin_bottom(PANE_MARGIN_BOTTOM);
    w.set_margin_start(PANE_MARGIN_START);
    w.set_margin_end(PANE_MARGIN_END);
}

struct Pane {
    id: usize,
    term: Rc<Term>,
    frame: gtk4::Box,
    title: gtk4::Label,
    commit: RefCell<Option<glib::SignalHandlerId>>,
}

thread_local! {
    static HOMES: RefCell<Vec<(Weak<Term>, Weak<PaneTree>)>> = RefCell::new(Vec::new());
}

pub fn home_of(term: &Rc<Term>) -> Option<Rc<PaneTree>> {
    HOMES.with(|h| {
        let mut v = h.borrow_mut();
        v.retain(|(t, p)| t.upgrade().is_some() && p.upgrade().is_some());
        v.iter()
            .find(|(t, _)| t.upgrade().map(|x| Rc::ptr_eq(&x, term)).unwrap_or(false))
            .and_then(|(_, p)| p.upgrade())
    })
}

fn register_home(term: &Rc<Term>, tree: &Rc<PaneTree>) {
    HOMES.with(|h| {
        let mut v = h.borrow_mut();
        v.retain(|(t, p)| t.upgrade().is_some() && p.upgrade().is_some());
        v.retain(|(t, _)| t.upgrade().map(|x| !Rc::ptr_eq(&x, term)).unwrap_or(false));
        v.push((Rc::downgrade(term), Rc::downgrade(tree)));
    });
}

fn unregister_home(term: &Rc<Term>) {
    HOMES.with(|h| {
        let mut v = h.borrow_mut();
        v.retain(|(t, p)| {
            t.upgrade().is_some()
                && p.upgrade().is_some()
                && t.upgrade().map(|x| !Rc::ptr_eq(&x, term)).unwrap_or(false)
        });
    });
}

fn make_pane(id: usize, term: Rc<Term>) -> Rc<Pane> {
    let frame = gtk4::Box::new(Orientation::Vertical, 0);
    frame.set_hexpand(true);
    frame.set_vexpand(true);
    apply_pane_margins(&frame);

    let title = gtk4::Label::new(None);
    title.set_xalign(0.0);
    title.set_ellipsize(pango::EllipsizeMode::Middle);
    title.set_single_line_mode(true);
    title.set_can_target(false);
    title.set_margin_bottom(4);
    title.add_css_class("vpane-title");
    title.set_visible(false);
    frame.append(&title);

    let term_w = term.root().clone().upcast::<gtk4::Widget>();
    term_w.set_hexpand(true);
    term_w.set_vexpand(true);
    frame.append(&term_w);

    Rc::new(Pane {
        id,
        term,
        frame,
        title,
        commit: RefCell::new(None),
    })
}

fn build_widgets(node: &Node, panes: &[Rc<Pane>]) -> Option<gtk4::Widget> {
    match node {
        Node::Leaf(id) => panes
            .iter()
            .find(|p| p.id == *id)
            .map(|p| p.frame.clone().upcast::<gtk4::Widget>()),
        Node::Split {
            vertical_divider,
            a,
            b,
            ..
        } => {
            let wa = build_widgets(a, panes)?;
            let wb = build_widgets(b, panes)?;
            let paned = Paned::new(if *vertical_divider {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            });
            paned.set_wide_handle(false);
            paned.set_resize_start_child(true);
            paned.set_resize_end_child(true);
            paned.set_shrink_start_child(false);
            paned.set_shrink_end_child(false);
            paned.set_focusable(false);
            paned.add_css_class("vpane");
            paned.set_start_child(Some(&wa));
            paned.set_end_child(Some(&wb));
            Some(paned.upcast::<gtk4::Widget>())
        }
    }
}

/// The position to set on a Paned that is about to change size. GTK scales the
/// position itself at the next layout (pos * new / old), so set the value that
/// scales to `wanted`.
fn position_before_layout(wanted: f64, old: f64, new: f64) -> i32 {
    if old > 0.0 && (old - new).abs() > 0.5 {
        (wanted * old / new).round() as i32
    } else {
        wanted.round() as i32
    }
}

fn place_node(node: &Node, widget: &gtk4::Widget, w: f64, h: f64) {
    match node {
        Node::Leaf(_) => {}
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            if let Ok(paned) = widget.clone().downcast::<Paned>() {
                let r = panetree::clamp_ratio(*ratio);
                let handle = 1.0;
                if *vertical_divider {
                    let pos = ((w - handle).max(0.0) * r).round() as i32;
                    let old = paned.width() as f64;
                    paned.set_position(position_before_layout(pos as f64, old, w));
                    let aw = pos as f64;
                    let bw = (w - handle - aw).max(0.0);
                    if let Some(c) = paned.start_child() {
                        place_node(a, &c, aw, h);
                    }
                    if let Some(c) = paned.end_child() {
                        place_node(b, &c, bw, h);
                    }
                } else {
                    let pos = ((h - handle).max(0.0) * r).round() as i32;
                    let old = paned.height() as f64;
                    paned.set_position(position_before_layout(pos as f64, old, h));
                    let ah = pos as f64;
                    let bh = (h - handle - ah).max(0.0);
                    if let Some(c) = paned.start_child() {
                        place_node(a, &c, w, ah);
                    }
                    if let Some(c) = paned.end_child() {
                        place_node(b, &c, w, bh);
                    }
                }
            }
        }
    }
}

fn read_ratios_walk(node: &mut Node, widget: &gtk4::Widget, w: f64, h: f64) {
    match node {
        Node::Leaf(_) => {}
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            if let Ok(paned) = widget.clone().downcast::<Paned>() {
                let real = if *vertical_divider {
                    paned.width() as f64
                } else {
                    paned.height() as f64
                };
                let expected = if *vertical_divider { w } else { h };
                if (real - expected).abs() > 2.0 {
                    return;
                }
                let size = expected;
                let start = paned.start_child();
                let end = paned.end_child();
                let pos = paned.position() as f64;
                if size > 0.0 {
                    if let (Some(sc), Some(ec)) = (start.as_ref(), end.as_ref()) {
                        if sc.is_visible() && ec.is_visible() {
                            let new_ratio = panetree::clamp_ratio(pos / size);
                            let old_px = *ratio * size;
                            if (pos - old_px).abs() > 1.0 {
                                *ratio = new_ratio;
                            }
                        }
                    }
                }
                let handle = 1.0;
                if *vertical_divider {
                    let aw = pos;
                    let bw = (w - handle - aw).max(0.0);
                    if let Some(c) = start {
                        read_ratios_walk(a, &c, aw, h);
                    }
                    if let Some(c) = end {
                        read_ratios_walk(b, &c, bw, h);
                    }
                } else {
                    let ah = pos;
                    let bh = (h - handle - ah).max(0.0);
                    if let Some(c) = start {
                        read_ratios_walk(a, &c, w, ah);
                    }
                    if let Some(c) = end {
                        read_ratios_walk(b, &c, w, bh);
                    }
                }
            }
        }
    }
}

fn show_paned_children(w: &gtk4::Widget) {
    if let Ok(paned) = w.clone().downcast::<Paned>() {
        if let Some(c) = paned.start_child() {
            c.set_visible(true);
            show_paned_children(&c);
        }
        if let Some(c) = paned.end_child() {
            c.set_visible(true);
            show_paned_children(&c);
        }
    } else if let Ok(box_) = w.clone().downcast::<gtk4::Box>() {
        let mut child = box_.first_child();
        while let Some(c) = child {
            let next = c.next_sibling();
            show_paned_children(&c);
            child = next;
        }
    }
}

fn layout_walk(node: &Node, panes: &[Rc<Pane>]) -> crate::session::Layout {
    match node {
        Node::Leaf(id) => {
            let term = panes.iter().find(|p| p.id == *id).map(|p| p.term.clone());
            let (cwd, title) = match term {
                Some(t) => (t.base_dir(), Some(t.title())),
                None => (None, None),
            };
            crate::session::Layout::Pane {
                cwd,
                title,
                scrollback: None,
            }
        }
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            let first = layout_walk(a, panes);
            let second = layout_walk(b, panes);
            crate::session::Layout::Split {
                vertical_divider: *vertical_divider,
                ratio: ratio.clamp(0.1, 0.9),
                first: Box::new(first),
                second: Box::new(second),
            }
        }
    }
}

fn ratios_text(node: &Node) -> String {
    let mut out = Vec::new();
    fn walk(node: &Node, out: &mut Vec<String>) {
        if let Node::Split { ratio, a, b, .. } = node {
            out.push(format!("{:.2}", ratio));
            walk(a, out);
            walk(b, out);
        }
    }
    walk(node, &mut out);
    if out.is_empty() {
        "-".to_string()
    } else {
        out.join(",")
    }
}

pub struct PaneTree {
    container: gtk4::Box,
    panes: RefCell<Vec<Rc<Pane>>>,
    tree: RefCell<Node>,
    active_id: Cell<usize>,
    next_id: Cell<usize>,
    zoomed: Cell<bool>,
    broadcast: Cell<bool>,
    tab_id: Cell<usize>,
    dim: Cell<bool>,
    titles: Cell<bool>,
    self_weak: RefCell<Weak<PaneTree>>,
    last: RefCell<Option<Rc<Term>>>,
}

impl PaneTree {
    pub fn new(first: Rc<Term>) -> Rc<PaneTree> {
        ensure_divider_css();
        let container = gtk4::Box::new(Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        {
            let c = container.clone();
            crate::timers::idle_add_local_once(move || {
                c.set_margin_top(0);
                c.set_margin_bottom(0);
                c.set_margin_start(0);
                c.set_margin_end(0);
            });
        }

        let pane = make_pane(1, first.clone());
        let frame_w = pane.frame.clone().upcast::<gtk4::Widget>();
        container.append(&frame_w);

        let pane_for_tree = pane.clone();
        let first_for_tree = first.clone();
        let tree = Rc::new_cyclic(|weak| PaneTree {
            container,
            panes: RefCell::new(vec![pane_for_tree]),
            tree: RefCell::new(Node::Leaf(1)),
            active_id: Cell::new(1),
            next_id: Cell::new(2),
            zoomed: Cell::new(false),
            broadcast: Cell::new(false),
            tab_id: Cell::new(0),
            dim: Cell::new(true),
            titles: Cell::new(true),
            self_weak: RefCell::new(weak.clone()),
            last: RefCell::new(Some(first_for_tree)),
        });
        tree.connect_commit_for(&pane);
        register_home(&first, &tree);
        tree.refresh_look();
        tree
    }

    pub fn set_broadcast(&self, on: bool) {
        self.broadcast.set(on);
    }

    pub fn broadcast(&self) -> bool {
        self.broadcast.get()
    }

    pub fn tab_id(&self) -> usize {
        self.tab_id.get()
    }

    pub fn set_tab_id(&self, id: usize) {
        self.tab_id.set(id);
    }

    pub fn set_look(&self, dim: bool, titles: bool) {
        self.dim.set(dim);
        self.titles.set(titles);
        self.refresh_look();
    }

    fn connect_commit_for(&self, pane: &Rc<Pane>) {
        let weak = self.self_weak.borrow().clone();
        let term_weak = Rc::downgrade(&pane.term);
        let id = pane.term.widget().connect_commit(move |_t, text, _size| {
            crate::crash::guard("commit", || {
                let tree = match weak.upgrade() {
                    Some(t) => t,
                    None => return,
                };
                let term_c = match term_weak.upgrade() {
                    Some(t) => t,
                    None => return,
                };
                if !tree.broadcast.get() {
                    return;
                }
                let active = tree.active();
                if !Rc::ptr_eq(&active, &term_c) {
                    return;
                }
                let others: Vec<Rc<Term>> = tree
                    .terms()
                    .into_iter()
                    .filter(|t| !Rc::ptr_eq(t, &term_c))
                    .collect();
                for t in others {
                    t.feed_raw(text.as_bytes());
                }
            });
        });
        *pane.commit.borrow_mut() = Some(id);
    }

    fn disconnect_commit(&self, pane: &Rc<Pane>) {
        if let Some(id) = pane.commit.borrow_mut().take() {
            pane.term.widget().disconnect(id);
        }
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.container.clone().upcast::<gtk4::Widget>()
    }

    pub fn active(&self) -> Rc<Term> {
        let id = self.active_id.get();
        let panes = self.panes.borrow();
        if let Some(p) = panes.iter().find(|p| p.id == id) {
            return p.term.clone();
        }
        if let Some(p) = panes.first() {
            return p.term.clone();
        }
        drop(panes);
        self.last
            .borrow()
            .clone()
            .expect("PaneTree has no terminal")
    }

    pub fn terms(&self) -> Vec<Rc<Term>> {
        let tree = self.tree.borrow();
        let ids = panetree::leaves(&tree);
        let panes = self.panes.borrow();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(p) = panes.iter().find(|p| p.id == id) {
                out.push(p.term.clone());
            }
        }
        out
    }

    pub fn len(&self) -> usize {
        self.panes.borrow().len()
    }

    pub fn active_index(&self) -> usize {
        let tree = self.tree.borrow();
        let ids = panetree::leaves(&tree);
        let cur = self.active_id.get();
        ids.iter().position(|id| *id == cur).unwrap_or(0)
    }

    pub fn set_active_index(&self, i: usize) {
        let tree = self.tree.borrow();
        let ids = panetree::leaves(&tree);
        if ids.is_empty() {
            return;
        }
        let idx = i.min(ids.len() - 1);
        let id = ids[idx];
        drop(tree);
        if self.zoomed.get() && id != self.active_id.get() {
            self.end_zoom();
        }
        self.active_id.set(id);
        self.refresh_look();
    }

    pub fn layout(&self) -> crate::session::Layout {
        self.read_ratios();
        let panes = self.panes.borrow();
        let tree = self.tree.borrow();
        layout_walk(&tree, &panes)
    }

    pub fn split(&self, vertical_divider: bool, new_term: Rc<Term>) {
        let idx = self.active_index();
        self.split_at(idx, vertical_divider, new_term, 0.5);
    }

    pub fn split_at(
        &self,
        index: usize,
        vertical_divider: bool,
        new_term: Rc<Term>,
        ratio: f64,
    ) {
        self.read_ratios();
        self.end_zoom();

        let target_id = {
            let tree = self.tree.borrow();
            let ids = panetree::leaves(&tree);
            if ids.is_empty() {
                return;
            }
            if index < ids.len() {
                ids[index]
            } else {
                ids[ids.len() - 1]
            }
        };

        let new_id = self.next_id.get();
        self.next_id.set(new_id + 1);
        {
            let mut tree = self.tree.borrow_mut();
            if !panetree::split_leaf(&mut tree, target_id, vertical_divider, ratio, new_id) {
                return;
            }
        }

        let new_pane = make_pane(new_id, new_term.clone());
        self.panes.borrow_mut().push(new_pane.clone());
        self.connect_commit_for(&new_pane);
        self.active_id.set(new_id);
        *self.last.borrow_mut() = Some(new_term.clone());
        if let Some(tree_rc) = self.self_weak.borrow().upgrade() {
            register_home(&new_term, &tree_rc);
        }

        self.rebuild();
        self.refresh_look();
        self.focus_active();
    }

    pub fn join(&self, term: Rc<Term>, vertical_divider: bool) {
        let idx = self.active_index();
        self.split_at(idx, vertical_divider, term, 0.5);
    }

    pub fn spot(&self, term: &Rc<Term>) -> Option<panetree::Spot> {
        self.read_ratios();
        let id = {
            let panes = self.panes.borrow();
            panes
                .iter()
                .find(|p| Rc::ptr_eq(&p.term, term))
                .map(|p| p.id)?
        };
        let tree = self.tree.borrow();
        panetree::spot(&tree, id)
    }

    pub fn put_back(&self, spot: &panetree::Spot, new_term: Rc<Term>) -> bool {
        self.read_ratios();
        self.end_zoom();

        let new_id = self.next_id.get();
        {
            let mut tree = self.tree.borrow_mut();
            if !panetree::put_back(&mut tree, spot, new_id) {
                return false;
            }
        }
        self.next_id.set(new_id + 1);

        let new_pane = make_pane(new_id, new_term.clone());
        self.panes.borrow_mut().push(new_pane.clone());
        self.connect_commit_for(&new_pane);
        self.active_id.set(new_id);
        *self.last.borrow_mut() = Some(new_term.clone());
        if let Some(tree_rc) = self.self_weak.borrow().upgrade() {
            register_home(&new_term, &tree_rc);
        }

        self.rebuild();
        self.refresh_look();
        self.focus_active();
        true
    }

    pub fn remove(&self, term: &Rc<Term>) -> usize {
        self.drop_focus();
        self.read_ratios();
        let was_zoomed = self.zoomed.get();
        self.end_zoom();

        let (id, idx) = {
            let panes = self.panes.borrow();
            match panes.iter().enumerate().find(|(_, p)| Rc::ptr_eq(&p.term, term)) {
                Some((i, p)) => (p.id, i),
                None => return panes.len(),
            }
        };
        if self.panes.borrow().len() <= 1 {
            return 1;
        }
        let was_active = id == self.active_id.get();

        let removed_pane = {
            let panes = self.panes.borrow();
            panes.iter().find(|p| p.id == id).cloned()
        };
        let removed_pane = match removed_pane {
            Some(p) => p,
            None => return self.panes.borrow().len(),
        };

        let new_active_id = if was_active {
            let tree = self.tree.borrow();
            panetree::heir(&tree, id)
        } else {
            None
        };

        {
            let mut tree = self.tree.borrow_mut();
            panetree::remove_leaf(&mut tree, id);
        }

        self.disconnect_commit(&removed_pane);
        unregister_home(&removed_pane.term);
        {
            let mut panes = self.panes.borrow_mut();
            if idx < panes.len() {
                panes.remove(idx);
            }
        }
        removed_pane.term.close();

        if let Some(nid) = new_active_id {
            self.active_id.set(nid);
        } else if was_active {
            let panes = self.panes.borrow();
            if let Some(p) = panes.first() {
                self.active_id.set(p.id);
            }
        }
        if let Some(p) = self.panes.borrow().iter().find(|p| p.id == self.active_id.get()) {
            *self.last.borrow_mut() = Some(p.term.clone());
        }

        self.rebuild();
        self.refresh_look();
        self.focus_active();
        if was_zoomed && !was_active && self.panes.borrow().len() >= 2 {
            self.zoom();
        }
        self.panes.borrow().len()
    }

    pub fn take(&self, term: &Rc<Term>) -> bool {
        self.drop_focus();
        self.read_ratios();
        self.end_zoom();

        let (id, idx) = {
            let panes = self.panes.borrow();
            match panes.iter().enumerate().find(|(_, p)| Rc::ptr_eq(&p.term, term)) {
                Some((i, p)) => (p.id, i),
                None => return false,
            }
        };
        if self.panes.borrow().len() <= 1 {
            return false;
        }
        let was_active = id == self.active_id.get();

        let removed_pane = {
            let panes = self.panes.borrow();
            panes.iter().find(|p| p.id == id).cloned()
        };
        let removed_pane = match removed_pane {
            Some(p) => p,
            None => return false,
        };

        let new_active_id = if was_active {
            let tree = self.tree.borrow();
            panetree::heir(&tree, id)
        } else {
            None
        };

        {
            let mut tree = self.tree.borrow_mut();
            panetree::remove_leaf(&mut tree, id);
        }

        self.disconnect_commit(&removed_pane);
        unregister_home(&removed_pane.term);
        {
            let mut panes = self.panes.borrow_mut();
            if idx < panes.len() {
                panes.remove(idx);
            }
        }

        let frame_w = removed_pane.frame.clone().upcast::<gtk4::Widget>();
        detach(&frame_w);
        let term_w = removed_pane.term.root().clone().upcast::<gtk4::Widget>();
        removed_pane.frame.remove(&term_w);

        if let Some(nid) = new_active_id {
            self.active_id.set(nid);
        } else if was_active {
            let panes = self.panes.borrow();
            if let Some(p) = panes.first() {
                self.active_id.set(p.id);
            }
        }
        if let Some(p) = self.panes.borrow().iter().find(|p| p.id == self.active_id.get()) {
            *self.last.borrow_mut() = Some(p.term.clone());
        }

        self.rebuild();
        self.refresh_look();
        self.focus_active();
        true
    }

    pub fn release(&self) -> Option<Rc<Term>> {
        self.drop_focus();
        self.read_ratios();
        self.end_zoom();
        if self.panes.borrow().len() != 1 {
            return None;
        }
        let pane = self.panes.borrow().first().cloned()?;
        self.disconnect_commit(&pane);
        unregister_home(&pane.term);
        let frame_w = pane.frame.clone().upcast::<gtk4::Widget>();
        detach(&frame_w);
        let term_w = pane.term.root().clone().upcast::<gtk4::Widget>();
        pane.frame.remove(&term_w);
        self.panes.borrow_mut().clear();
        *self.tree.borrow_mut() = Node::Leaf(0);
        *self.last.borrow_mut() = Some(pane.term.clone());
        self.zoomed.set(false);
        Some(pane.term.clone())
    }

    pub fn set_active(&self, term: &Rc<Term>) {
        let id = self
            .panes
            .borrow()
            .iter()
            .find(|p| Rc::ptr_eq(&p.term, term))
            .map(|p| p.id);
        if let Some(id) = id {
            if self.zoomed.get() && id != self.active_id.get() {
                self.end_zoom();
            }
            self.active_id.set(id);
            *self.last.borrow_mut() = Some(term.clone());
            self.refresh_look();
        }
    }

    pub fn focus_next(&self, step: i32) {
        self.read_ratios();
        self.end_zoom();
        let ids = {
            let tree = self.tree.borrow();
            panetree::leaves(&tree)
        };
        let cur = self.active_id.get();
        let id = match panetree::next_in_order(&ids, cur, step) {
            Some(id) => id,
            None => return,
        };
        self.active_id.set(id);
        if let Some(p) = self.panes.borrow().iter().find(|p| p.id == id) {
            *self.last.borrow_mut() = Some(p.term.clone());
        }
        self.refresh_look();
        self.focus_active();
    }

    pub fn focus_dir(&self, dir: Dir) {
        self.read_ratios();
        self.end_zoom();
        let cur = self.active_id.get();
        let next = {
            let tree = self.tree.borrow();
            panetree::neighbour(&tree, cur, dir)
        };
        if let Some(id) = next {
            self.active_id.set(id);
            if let Some(p) = self.panes.borrow().iter().find(|p| p.id == id) {
                *self.last.borrow_mut() = Some(p.term.clone());
            }
            self.refresh_look();
            self.focus_active();
        }
    }

    pub fn focus_active(&self) {
        let t = self.active();
        t.widget().grab_focus();
    }

    pub fn is_zoomed(&self) -> bool {
        self.zoomed.get()
    }

    pub fn zoom(&self) -> bool {
        if self.panes.borrow().len() <= 1 {
            return false;
        }
        let new_state = !self.zoomed.get();
        self.zoomed.set(new_state);
        if new_state {
            self.hide_other_children();
        } else {
            let root = self.container.clone().upcast::<gtk4::Widget>();
            show_paned_children(&root);
            self.place();
        }
        self.refresh_look();
        self.focus_active();
        new_state
    }

    fn hide_other_children(&self) {
        let active_id = self.active_id.get();
        let active_frame = {
            let panes = self.panes.borrow();
            panes
                .iter()
                .find(|p| p.id == active_id)
                .map(|p| p.frame.clone().upcast::<gtk4::Widget>())
        };
        let active_frame = match active_frame {
            Some(w) => w,
            None => return,
        };
        let root = self.container.clone().upcast::<gtk4::Widget>();
        hide_walk(&root, &active_frame);
    }

    pub fn swap(&self, step: i32) -> bool {
        self.read_ratios();
        self.end_zoom();
        let ids = {
            let tree = self.tree.borrow();
            panetree::leaves(&tree)
        };
        if ids.len() <= 1 {
            return false;
        }
        let cur = self.active_id.get();
        let pos = match ids.iter().position(|id| *id == cur) {
            Some(p) => p as i32,
            None => return false,
        };
        let n = ids.len() as i32;
        let other_pos = ((pos + step) % n + n) % n;
        let other_id = ids[other_pos as usize];
        if other_id == cur {
            return false;
        }
        let changed = {
            let mut tree = self.tree.borrow_mut();
            panetree::swap(&mut tree, cur, other_id)
        };
        if !changed {
            return false;
        }
        self.rebuild();
        self.refresh_look();
        self.focus_active();
        true
    }

    pub fn turn(&self) -> bool {
        self.read_ratios();
        self.end_zoom();
        if self.panes.borrow().len() <= 1 {
            return false;
        }
        {
            let mut tree = self.tree.borrow_mut();
            panetree::turn(&mut tree);
        }
        self.rebuild();
        self.refresh_look();
        self.focus_active();
        true
    }

    pub fn equalize(&self) -> bool {
        self.read_ratios();
        self.end_zoom();
        if self.panes.borrow().len() <= 1 {
            return false;
        }
        {
            let mut tree = self.tree.borrow_mut();
            panetree::equalize(&mut tree);
        }
        self.place();
        self.refresh_look();
        true
    }

    pub fn push(&self, dir: Dir, step: f64) -> bool {
        self.read_ratios();
        self.end_zoom();
        if self.panes.borrow().len() <= 1 {
            return false;
        }
        let cur = self.active_id.get();
        let changed = {
            let mut tree = self.tree.borrow_mut();
            panetree::push(&mut tree, cur, dir, step)
        };
        if !changed {
            return false;
        }
        self.place();
        self.refresh_look();
        true
    }

    pub fn title_texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        let ids = {
            let tree = self.tree.borrow();
            panetree::leaves(&tree)
        };
        let panes = self.panes.borrow();
        for id in ids {
            if let Some(p) = panes.iter().find(|p| p.id == id) {
                if p.title.is_visible() {
                    out.push(p.title.text().to_string());
                }
            }
        }
        out
    }

    pub fn refresh_titles(&self) {
        let active_id = self.active_id.get();
        let zoomed = self.zoomed.get();
        let multi = self.panes.borrow().len() > 1;
        let titles = self.titles.get();
        let panes: Vec<Rc<Pane>> = self.panes.borrow().clone();
        for p in panes {
            let show = titles && (multi || (zoomed && p.id == active_id));
            if !show {
                continue;
            }
            let mut text = p.term.title();
            if zoomed && p.id == active_id {
                let idx = self.active_index() + 1;
                let n = self.len();
                text = format!("zoom {}/{} \u{00b7} {}", idx, n, text);
            }
            if p.title.text().as_str() != text {
                p.title.set_text(&text);
            }
        }
    }

    pub fn dump(&self) -> String {
        self.read_ratios();
        let panes = self.panes.borrow();
        let n = panes.len();
        let active = {
            let tree = self.tree.borrow();
            let ids = panetree::leaves(&tree);
            ids.iter()
                .position(|id| *id == self.active_id.get())
                .map(|i| i + 1)
                .unwrap_or(0)
        };
        let tree = self.tree.borrow();
        format!(
            "PANES n={} active={} tree={} broadcast={} zoom={} ratios={}",
            n,
            active,
            panetree::shape(&tree),
            self.broadcast.get(),
            self.zoomed.get(),
            ratios_text(&tree)
        )
    }

    fn read_ratios(&self) {
        if self.zoomed.get() {
            return;
        }
        let root_w = match self.container.first_child() {
            Some(w) => w,
            None => return,
        };
        let w = self.container.width() as f64;
        let h = self.container.height() as f64;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let mut tree = self.tree.borrow_mut();
        read_ratios_walk(&mut tree, &root_w, w, h);
    }

    fn end_zoom(&self) {
        if self.zoomed.get() {
            self.zoomed.set(false);
            let root = self.container.clone().upcast::<gtk4::Widget>();
            show_paned_children(&root);
            self.place();
            self.refresh_look();
        }
    }

    fn drop_focus(&self) {
        if let Some(root) = self.container.root() {
            let focus = gtk4::prelude::RootExt::focus(&root);
            if let Some(f) = focus {
                let container_w = self.container.clone().upcast::<gtk4::Widget>();
                if f == container_w || f.is_ancestor(&container_w) {
                    gtk4::prelude::RootExt::set_focus(&root, None::<&gtk4::Widget>);
                }
            }
        }
    }

    fn rebuild(&self) {
        self.drop_focus();

        let frames: Vec<gtk4::Widget> = self
            .panes
            .borrow()
            .iter()
            .map(|p| p.frame.clone().upcast::<gtk4::Widget>())
            .collect();
        for frame_w in frames {
            detach(&frame_w);
        }

        while let Some(child) = self.container.first_child() {
            self.container.remove(&child);
        }

        let tree_clone = self.tree.borrow().clone();
        let panes_clone: Vec<Rc<Pane>> = self.panes.borrow().clone();
        let root_w = build_widgets(&tree_clone, &panes_clone);
        if let Some(w) = root_w {
            self.container.append(&w);
        }
        self.place();
        self.refresh_look();
    }

    fn place(&self) {
        self.place_inner(true);
    }

    fn place_inner(&self, allow_retry: bool) {
        let w = self.container.width();
        let h = self.container.height();
        if w <= 0 || h <= 0 {
            if allow_retry {
                self.schedule_place_idle();
            }
            return;
        }
        let tree_clone = self.tree.borrow().clone();
        if let Some(root_w) = self.container.first_child() {
            place_node(&tree_clone, &root_w, w as f64, h as f64);
        }
    }

    fn schedule_place_idle(&self) {
        let weak = self.self_weak.borrow().clone();
        crate::timers::idle_add_local_once(move || {
            if let Some(tree) = weak.upgrade() {
                let w = tree.container.width();
                let h = tree.container.height();
                if w > 0 && h > 0 {
                    tree.place_inner(false);
                } else {
                    let weak2 = tree.self_weak.borrow().clone();
                    crate::timers::timeout_add_local_once(Duration::from_millis(30), move || {
                        if let Some(t2) = weak2.upgrade() {
                            t2.place_inner(false);
                        }
                    });
                }
            }
        });
    }

    fn refresh_look(&self) {
        let active_id = self.active_id.get();
        let multi = self.panes.borrow().len() > 1;
        let dim = self.dim.get();
        let titles = self.titles.get();
        let zoomed = self.zoomed.get();
        let panes: Vec<Rc<Pane>> = self.panes.borrow().clone();
        for p in panes {
            let op = if dim && multi && p.id != active_id {
                0.72
            } else {
                1.0
            };
            p.frame.set_opacity(op);

            let show_title = titles && (multi || (zoomed && p.id == active_id));
            p.title.set_visible(show_title);
            if p.id == active_id {
                p.title.add_css_class("vpane-title-on");
            } else {
                p.title.remove_css_class("vpane-title-on");
            }
            if show_title {
                let mut text = p.term.title();
                if zoomed && p.id == active_id {
                    let idx = self.active_index() + 1;
                    let n = self.len();
                    text = format!("zoom {}/{} \u{00b7} {}", idx, n, text);
                }
                if p.title.text().as_str() != text {
                    p.title.set_text(&text);
                }
            }
        }
    }
}

fn detach(w: &gtk4::Widget) {
    if let Some(parent) = w.parent() {
        if let Ok(paned) = parent.clone().downcast::<Paned>() {
            if paned.start_child().as_ref() == Some(w) {
                paned.set_start_child(None::<&gtk4::Widget>);
            } else if paned.end_child().as_ref() == Some(w) {
                paned.set_end_child(None::<&gtk4::Widget>);
            }
        } else if let Ok(box_) = parent.clone().downcast::<gtk4::Box>() {
            box_.remove(w);
        }
    }
}

fn hide_walk(w: &gtk4::Widget, active_frame: &gtk4::Widget) {
    if let Ok(paned) = w.clone().downcast::<Paned>() {
        let start = paned.start_child();
        let end = paned.end_child();
        let start_has = start
            .as_ref()
            .map(|c| c == active_frame || active_frame.is_ancestor(c))
            .unwrap_or(false);
        let end_has = end
            .as_ref()
            .map(|c| c == active_frame || active_frame.is_ancestor(c))
            .unwrap_or(false);
        if start_has && !end_has {
            if let Some(c) = end {
                c.set_visible(false);
            }
            if let Some(c) = start {
                hide_walk(&c, active_frame);
            }
        } else if end_has && !start_has {
            if let Some(c) = start {
                c.set_visible(false);
            }
            if let Some(c) = end {
                hide_walk(&c, active_frame);
            }
        } else {
            if let Some(c) = start {
                hide_walk(&c, active_frame);
            }
            if let Some(c) = end {
                hide_walk(&c, active_frame);
            }
        }
    } else if let Ok(box_) = w.clone().downcast::<gtk4::Box>() {
        let mut child = box_.first_child();
        while let Some(c) = child {
            let next = c.next_sibling();
            hide_walk(&c, active_frame);
            child = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ratios_text;
    use crate::panetree::Node;

    #[test]
    fn ratios_text_leaf() {
        assert_eq!(ratios_text(&Node::Leaf(1)), "-");
    }

    #[test]
    fn ratios_text_split() {
        let n = Node::Split {
            vertical_divider: true,
            ratio: 0.5,
            a: Box::new(Node::Leaf(1)),
            b: Box::new(Node::Split {
                vertical_divider: false,
                ratio: 0.333,
                a: Box::new(Node::Leaf(2)),
                b: Box::new(Node::Leaf(3)),
            }),
        };
        assert_eq!(ratios_text(&n), "0.50,0.33");
    }

    #[test]
    fn position_before_layout_cases() {
        assert_eq!(super::position_before_layout(333.0, 500.0, 667.0), 250);
        assert_eq!(super::position_before_layout(333.0, 0.0, 667.0), 333);
        assert_eq!(super::position_before_layout(333.0, 667.0, 667.0), 333);
    }
}
