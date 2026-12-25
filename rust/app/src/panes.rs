// Pane tree for one tab: pure model plus GTK widget tree.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{Orientation, Paned};
use vte4::prelude::*;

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
        crate::omarchy::style(&provider,
            "paned.vpane > separator { min-width: 1px; min-height: 1px; background-color: transparent; background-image: image(alpha(currentColor, 0.14)); background-repeat: no-repeat; background-position: center; } paned.vpane.horizontal > separator { background-size: 1px 100%; } paned.vpane.vertical > separator { background-size: 100% 1px; }",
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

fn apply_pane_margins(w: &gtk4::Widget) {
    w.set_margin_top(PANE_MARGIN_TOP);
    w.set_margin_bottom(PANE_MARGIN_BOTTOM);
    w.set_margin_start(PANE_MARGIN_START);
    w.set_margin_end(PANE_MARGIN_END);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug)]
enum Node {
    Leaf(usize),
    Split {
        vertical_divider: bool,
        a: Box<Node>,
        b: Box<Node>,
    },
}

fn split_leaf(node: &mut Node, target: usize, vertical_divider: bool, new_id: usize) -> bool {
    match node {
        Node::Leaf(id) => {
            if *id == target {
                let old = Node::Leaf(*id);
                *node = Node::Split {
                    vertical_divider,
                    a: Box::new(old),
                    b: Box::new(Node::Leaf(new_id)),
                };
                true
            } else {
                false
            }
        }
        Node::Split { a, b, .. } => {
            if split_leaf(a, target, vertical_divider, new_id) {
                return true;
            }
            split_leaf(b, target, vertical_divider, new_id)
        }
    }
}

fn remove_leaf(node: &mut Node, target: usize) -> bool {
    let old = std::mem::replace(node, Node::Leaf(0));
    match old {
        Node::Leaf(id) => {
            *node = Node::Leaf(id);
            id == target
        }
        Node::Split {
            vertical_divider,
            mut a,
            mut b,
        } => {
            if let Node::Leaf(id) = a.as_ref() {
                if *id == target {
                    *node = *b;
                    return true;
                }
            }
            if let Node::Leaf(id) = b.as_ref() {
                if *id == target {
                    *node = *a;
                    return true;
                }
            }
            if remove_leaf(&mut a, target) {
                *node = Node::Split {
                    vertical_divider,
                    a,
                    b,
                };
                return true;
            }
            if remove_leaf(&mut b, target) {
                *node = Node::Split {
                    vertical_divider,
                    a,
                    b,
                };
                return true;
            }
            *node = Node::Split {
                vertical_divider,
                a,
                b,
            };
            false
        }
    }
}

fn leaves(node: &Node) -> Vec<usize> {
    match node {
        Node::Leaf(id) => vec![*id],
        Node::Split { a, b, .. } => {
            let mut v = leaves(a);
            v.extend(leaves(b));
            v
        }
    }
}

fn layout_walk(
    node: &Node,
    widget: &gtk4::Widget,
    terms: &[(usize, Rc<Term>)],
) -> crate::session::Layout {
    match node {
        Node::Leaf(id) => {
            let term = terms
                .iter()
                .find(|(tid, _)| tid == id)
                .map(|(_, t)| t.clone());
            let (cwd, title) = match term {
                Some(t) => (t.cwd(), Some(t.title())),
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
            a,
            b,
        } => {
            let paned = widget.clone().downcast::<Paned>().ok();
            let (ratio, start_w, end_w) = match &paned {
                Some(p) => {
                    let size = if *vertical_divider {
                        p.width()
                    } else {
                        p.height()
                    };
                    let pos = p.position();
                    let ratio = if size > 0 {
                        (pos as f64 / size as f64).clamp(0.1, 0.9)
                    } else {
                        0.5
                    };
                    (ratio, p.start_child(), p.end_child())
                }
                None => (0.5, None, None),
            };
            let first = match start_w {
                Some(w) => layout_walk(a, &w, terms),
                None => crate::session::Layout::Pane {
                    cwd: None,
                    title: None,
                    scrollback: None,
                },
            };
            let second = match end_w {
                Some(w) => layout_walk(b, &w, terms),
                None => crate::session::Layout::Pane {
                    cwd: None,
                    title: None,
                    scrollback: None,
                },
            };
            crate::session::Layout::Split {
                vertical_divider: *vertical_divider,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }
        }
    }
}

#[cfg(test)]
fn first_leaf(node: &Node) -> usize {
    match node {
        Node::Leaf(id) => *id,
        Node::Split { a, .. } => first_leaf(a),
    }
}

fn shape(node: &Node) -> String {
    match node {
        Node::Leaf(_) => "T".to_string(),
        Node::Split {
            vertical_divider,
            a,
            b,
        } => {
            let tag = if *vertical_divider { "H" } else { "V" };
            format!("{}({},{})", tag, shape(a), shape(b))
        }
    }
}

// Pick the next pane id in reading order. An empty list has no next pane,
// an unknown current id falls back to the first pane, and the walk wraps
// around at both ends.
fn next_in_order(leaves: &[usize], cur: usize, delta: i32) -> Option<usize> {
    if leaves.is_empty() {
        return None;
    }
    let n = leaves.len() as i32;
    let pos = match leaves.iter().position(|id| *id == cur) {
        Some(p) => p as i32,
        None => return Some(leaves[0]),
    };
    let next = ((pos + delta) % n + n) % n;
    Some(leaves[next as usize])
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

fn replace_child(parent: &gtk4::Widget, old: &gtk4::Widget, new: &gtk4::Widget) {
    if let Ok(paned) = parent.clone().downcast::<Paned>() {
        if paned.start_child().as_ref() == Some(old) {
            paned.set_start_child(Some(new));
        } else if paned.end_child().as_ref() == Some(old) {
            paned.set_end_child(Some(new));
        }
    } else if let Ok(box_) = parent.clone().downcast::<gtk4::Box>() {
        box_.remove(old);
        box_.append(new);
    }
}

fn first_leaf_widget(w: &gtk4::Widget) -> gtk4::Widget {
    if let Ok(paned) = w.clone().downcast::<Paned>() {
        if let Some(start) = paned.start_child() {
            return first_leaf_widget(&start);
        }
        if let Some(end) = paned.end_child() {
            return first_leaf_widget(&end);
        }
    }
    w.clone()
}

fn set_ratio_position(paned: Paned, vertical_divider: bool, ratio: f64) {
    let ratio = ratio.clamp(0.1, 0.9);
    let paned_c = paned.clone();
    crate::timers::idle_add_local_once(move || {
        let size = if vertical_divider {
            paned_c.width()
        } else {
            paned_c.height()
        };
        if size > 0 {
            paned_c.set_position((size as f64 * ratio) as i32);
        } else {
            let paned_c2 = paned_c.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(30), move || {
                let size = if vertical_divider {
                    paned_c2.width()
                } else {
                    paned_c2.height()
                };
                if size > 0 {
                    paned_c2.set_position((size as f64 * ratio) as i32);
                }
            });
        }
    });
}

pub struct PaneTree {
    container: gtk4::Box,
    terms: RefCell<Vec<(usize, Rc<Term>)>>,
    active_id: Cell<usize>,
    next_id: Cell<usize>,
    tree: RefCell<Node>,
    broadcast: Cell<bool>,
    self_weak: RefCell<Weak<PaneTree>>,
}

impl PaneTree {
    pub fn new(first: Rc<Term>) -> Rc<PaneTree> {
        ensure_divider_css();
        let container = gtk4::Box::new(Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        // main.rs sets a 10 px margin on this page container; clear it so the
        // per-pane margins below are the only inset and the first pane is not
        // indented twice.
        {
            let c = container.clone();
            crate::timers::idle_add_local_once(move || {
                c.set_margin_top(0);
                c.set_margin_bottom(0);
                c.set_margin_start(0);
                c.set_margin_end(0);
            });
        }
        let w = first.root().clone().upcast::<gtk4::Widget>();
        apply_pane_margins(&w);
        container.append(&w);
        let first_c = first.clone();
        let tree = Rc::new_cyclic(|weak| PaneTree {
            container,
            terms: RefCell::new(vec![(1, first)]),
            active_id: Cell::new(1),
            next_id: Cell::new(2),
            tree: RefCell::new(Node::Leaf(1)),
            broadcast: Cell::new(false),
            self_weak: RefCell::new(weak.clone()),
        });
        tree.connect_commit_for(&first_c);
        tree.update_opacity();
        tree
    }

    pub fn set_broadcast(&self, on: bool) {
        self.broadcast.set(on);
    }

    pub fn broadcast(&self) -> bool {
        self.broadcast.get()
    }

    fn connect_commit_for(&self, term: &Rc<Term>) {
        let weak = self.self_weak.borrow().clone();
        // Weak, because this closure lives on the terminal's own widget.
        let term_weak = Rc::downgrade(term);
        term.widget().connect_commit(move |_t, text, _size| {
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
                .terms
                .borrow()
                .iter()
                .filter(|(_, t)| !Rc::ptr_eq(t, &term_c))
                .map(|(_, t)| t.clone())
                .collect();
            for t in others {
                t.feed_raw(text.as_bytes());
            }
        });
});
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.container.clone().upcast::<gtk4::Widget>()
    }

    pub fn active(&self) -> Rc<Term> {
        let terms = self.terms.borrow();
        let id = self.active_id.get();
        terms
            .iter()
            .find(|(tid, _)| *tid == id)
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| terms[0].1.clone())
    }

    pub fn terms(&self) -> Vec<Rc<Term>> {
        let tree = self.tree.borrow();
        let terms = self.terms.borrow();
        let ids = leaves(&tree);
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some((_, t)) = terms.iter().find(|(tid, _)| *tid == id) {
                out.push(t.clone());
            }
        }
        out
    }

    pub fn len(&self) -> usize {
        self.terms.borrow().len()
    }

    pub fn active_index(&self) -> usize {
        let tree = self.tree.borrow();
        let ids = leaves(&tree);
        let cur = self.active_id.get();
        ids.iter().position(|id| *id == cur).unwrap_or(0)
    }

    pub fn set_active_index(&self, i: usize) {
        let tree = self.tree.borrow();
        let ids = leaves(&tree);
        if ids.is_empty() {
            return;
        }
        let idx = i.min(ids.len() - 1);
        let id = ids[idx];
        drop(tree);
        self.active_id.set(id);
        self.update_opacity();
    }

    pub fn layout(&self) -> crate::session::Layout {
        let terms = self.terms.borrow();
        let tree = self.tree.borrow();
        let root_widget = match self.container.first_child() {
            Some(w) => w,
            None => {
                return crate::session::Layout::Pane {
                    cwd: None,
                    title: None,
                    scrollback: None,
                }
            }
        };
        layout_walk(&tree, &root_widget, &terms)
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
        let new_id = self.next_id.get();
        self.next_id.set(new_id + 1);
        let target_id = {
            let tree = self.tree.borrow();
            let ids = leaves(&tree);
            if ids.is_empty() {
                return;
            }
            if index < ids.len() {
                ids[index]
            } else {
                ids[ids.len() - 1]
            }
        };
        {
            let mut tree = self.tree.borrow_mut();
            split_leaf(&mut tree, target_id, vertical_divider, new_id);
        }
        let old_term = {
            let terms = self.terms.borrow();
            terms
                .iter()
                .find(|(id, _)| *id == target_id)
                .map(|(_, t)| t.clone())
        };
        let old_term = match old_term {
            Some(t) => t,
            None => return,
        };
        self.terms.borrow_mut().push((new_id, new_term.clone()));
        self.connect_commit_for(&new_term);

        let old_widget = old_term.root().clone().upcast::<gtk4::Widget>();
        let new_widget = new_term.root().clone().upcast::<gtk4::Widget>();
        apply_pane_margins(&old_widget);
        apply_pane_margins(&new_widget);
        let paned = Paned::new(if vertical_divider {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        });
        paned.set_wide_handle(false);
        paned.set_resize_start_child(true);
        paned.set_resize_end_child(true);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);
        paned.add_css_class("vpane");

        if let Some(root) = self.container.root() {
            let focused_inside = match gtk4::prelude::RootExt::focus(&root) {
                Some(f) => f == old_widget || f.is_ancestor(&old_widget),
                None => false,
            };
            if focused_inside {
                gtk4::prelude::RootExt::set_focus(&root, None::<&gtk4::Widget>);
            }
        }
        if let Some(parent) = old_widget.parent() {
            replace_child(&parent, &old_widget, &paned.clone().upcast::<gtk4::Widget>());
        }
        paned.set_start_child(Some(&old_widget));
        paned.set_end_child(Some(&new_widget));
        set_ratio_position(paned, vertical_divider, ratio);

        self.active_id.set(new_id);
        self.update_opacity();
        self.focus_active();
    }

    pub fn remove(&self, term: &Rc<Term>) -> usize {
        let (id, idx) = {
            let terms = self.terms.borrow();
            match terms.iter().enumerate().find(|(_, (_, t))| Rc::ptr_eq(t, term)) {
                Some((i, (id, _))) => (*id, i),
                None => return terms.len(),
            }
        };
        if self.terms.borrow().len() <= 1 {
            return 1;
        }

        let removed_widget = term.root().clone().upcast::<gtk4::Widget>();
        let mut new_active_id: Option<usize> = None;
        if let Some(parent) = removed_widget.parent() {
            if let Ok(paned) = parent.clone().downcast::<Paned>() {
                let sibling = if paned.start_child().as_ref() == Some(&removed_widget) {
                    paned.end_child()
                } else {
                    paned.start_child()
                };
                if let Some(sib) = sibling {
                    let first_w = first_leaf_widget(&sib);
                    let found = self
                        .terms
                        .borrow()
                        .iter()
                        .find(|(_, t)| {
                            let w = t.root().clone().upcast::<gtk4::Widget>();
                            w == first_w
                        })
                        .map(|(tid, _)| *tid);
                    if let Some(tid) = found {
                        new_active_id = Some(tid);
                    }
                }
            }
        }

        // Clear the root focus before the surgery so GtkPaned's
        // gtk_paned_set_focus_child(NULL) does not walk a detached widget.
        if let Some(root) = self.container.root() {
            gtk4::prelude::RootExt::set_focus(&root, None::<&gtk4::Widget>);
        }

        {
            let mut tree = self.tree.borrow_mut();
            remove_leaf(&mut tree, id);
        }

        if let Some(parent) = removed_widget.parent() {
            if let Ok(paned) = parent.clone().downcast::<Paned>() {
                let sibling = if paned.start_child().as_ref() == Some(&removed_widget) {
                    paned.end_child()
                } else {
                    paned.start_child()
                };
                if let Some(sib) = sibling {
                    detach(&removed_widget);
                    detach(&sib);
                    if let Some(grand) = paned.parent() {
                        replace_child(
                            &grand,
                            paned.clone().upcast::<gtk4::Widget>().as_ref(),
                            &sib,
                        );
                    }
                }
            }
        }

        {
            let mut terms = self.terms.borrow_mut();
            if idx < terms.len() {
                terms.remove(idx);
            }
        }
        term.close();
        {
        }

        if let Some(nid) = new_active_id {
            self.active_id.set(nid);
        } else {
            let terms = self.terms.borrow();
            if let Some((first_id, _)) = terms.first() {
                self.active_id.set(*first_id);
            }
        }
        self.update_opacity();
        self.focus_active();
        self.terms.borrow().len()
    }

    pub fn set_active(&self, term: &Rc<Term>) {
        let id = self
            .terms
            .borrow()
            .iter()
            .find(|(_, t)| Rc::ptr_eq(t, term))
            .map(|(id, _)| *id);
        if let Some(id) = id {
            self.active_id.set(id);
            self.update_opacity();
        }
    }

    fn update_opacity(&self) {
        let active_id = self.active_id.get();
        let widgets: Vec<(usize, gtk4::Widget)> = {
            let terms = self.terms.borrow();
            terms
                .iter()
                .map(|(id, t)| (*id, t.root().clone().upcast::<gtk4::Widget>()))
                .collect()
        };
        let multi = widgets.len() > 1;
        for (id, w) in widgets {
            let op = if multi && id != active_id { 0.72 } else { 1.0 };
            w.set_opacity(op);
        }
    }

    pub fn focus_next(&self, step: i32) {
        let ids = {
            let tree = self.tree.borrow();
            leaves(&tree)
        };
        let cur = self.active_id.get();
        let id = match next_in_order(&ids, cur, step) {
            Some(id) => id,
            None => return,
        };
        self.active_id.set(id);
        self.update_opacity();
        self.focus_active();
    }

    pub fn focus_dir(&self, dir: Dir) {
        let active = self.active();
        let active_w = active.root().clone().upcast::<gtk4::Widget>();
        let root = self.container.clone().upcast::<gtk4::Widget>();
        let (ax, ay) = match active_w.compute_bounds(&root) {
            Some(r) => (
                r.x() as f32 + r.width() as f32 / 2.0,
                r.y() as f32 + r.height() as f32 / 2.0,
            ),
            None => return,
        };
        let mut best: Option<(f32, usize)> = None;
        for (id, t) in self.terms.borrow().iter() {
            if *id == self.active_id.get() {
                continue;
            }
            let w = t.root().clone().upcast::<gtk4::Widget>();
            let (cx, cy) = match w.compute_bounds(&root) {
                Some(r) => (
                    r.x() as f32 + r.width() as f32 / 2.0,
                    r.y() as f32 + r.height() as f32 / 2.0,
                ),
                None => continue,
            };
            let dx = cx - ax;
            let dy = cy - ay;
            let ok = match dir {
                Dir::Left => dx < -1.0 && dx.abs() >= dy.abs(),
                Dir::Right => dx > 1.0 && dx.abs() >= dy.abs(),
                Dir::Up => dy < -1.0 && dy.abs() >= dx.abs(),
                Dir::Down => dy > 1.0 && dy.abs() >= dx.abs(),
            };
            if !ok {
                continue;
            }
            let dist = dx * dx + dy * dy;
            if best.map(|(d, _)| dist < d).unwrap_or(true) {
                best = Some((dist, *id));
            }
        }
        if let Some((_, id)) = best {
            self.active_id.set(id);
            self.update_opacity();
            self.focus_active();
        }
    }

    pub fn focus_active(&self) {
        let t = self.active();
        t.widget().grab_focus();
    }

    pub fn dump(&self) -> String {
        let terms = self.terms.borrow();
        let n = terms.len();
        let active = terms
            .iter()
            .position(|(id, _)| *id == self.active_id.get())
            .map(|i| i + 1)
            .unwrap_or(0);
        let tree = self.tree.borrow();
        format!(
            "PANES n={} active={} tree={} broadcast={}",
            n,
            active,
            shape(&tree),
            self.broadcast.get()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{first_leaf, leaves, next_in_order, remove_leaf, shape, split_leaf, Node};

    #[test]
    fn split_root() {
        let mut n = Node::Leaf(1);
        assert!(split_leaf(&mut n, 1, true, 2));
        assert_eq!(shape(&n), "H(T,T)");
        assert_eq!(leaves(&n), vec![1, 2]);
    }

    #[test]
    fn split_nested() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 2);
        assert!(split_leaf(&mut n, 2, false, 3));
        assert_eq!(shape(&n), "H(T,V(T,T))");
        assert_eq!(leaves(&n), vec![1, 2, 3]);
    }

    #[test]
    fn remove_first_child() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 2);
        assert!(remove_leaf(&mut n, 1));
        assert_eq!(shape(&n), "T");
        assert_eq!(leaves(&n), vec![2]);
    }

    #[test]
    fn remove_second_child() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 2);
        assert!(remove_leaf(&mut n, 2));
        assert_eq!(shape(&n), "T");
        assert_eq!(leaves(&n), vec![1]);
    }

    #[test]
    fn remove_nested() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 2);
        split_leaf(&mut n, 2, false, 3);
        assert!(remove_leaf(&mut n, 2));
        assert_eq!(shape(&n), "H(T,T)");
        assert_eq!(leaves(&n), vec![1, 3]);
    }

    #[test]
    fn first_leaf_works() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 2);
        split_leaf(&mut n, 2, false, 3);
        assert_eq!(first_leaf(&n), 1);
    }

    #[test]
    fn next_in_order_empty() {
        assert_eq!(next_in_order(&[], 1, 1), None);
    }

    #[test]
    fn next_in_order_unknown_cur() {
        assert_eq!(next_in_order(&[4, 5, 6], 9, 1), Some(4));
    }

    #[test]
    fn next_in_order_wraps() {
        assert_eq!(next_in_order(&[1, 3, 2], 2, 1), Some(1));
        assert_eq!(next_in_order(&[1, 3, 2], 1, -1), Some(2));
    }

    #[test]
    fn next_in_order_uses_tree_order() {
        // Tree H(1, V(3, 2)) reads as 1, 3, 2.
        assert_eq!(next_in_order(&[1, 3, 2], 1, 1), Some(3));
        assert_eq!(next_in_order(&[1, 3, 2], 3, 1), Some(2));
    }

    #[test]
    fn next_in_order_negative_wraps() {
        assert_eq!(next_in_order(&[1, 3, 2], 1, -1), Some(2));
        assert_eq!(next_in_order(&[1, 3, 2], 2, -1), Some(3));
    }
}
