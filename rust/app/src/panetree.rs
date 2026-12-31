// Pure layout tree for terminal panes: split, remove, swap, turn, equalize,
// push borders, compute rectangles and find neighbours. No GTK, no IO.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Leaf(usize),
    /// `vertical_divider` true = side by side (a left, b right); false = stacked (a on top).
    /// `ratio` = part of `a`, MIN_RATIO..=MAX_RATIO.
    Split {
        vertical_divider: bool,
        ratio: f64,
        a: Box<Node>,
        b: Box<Node>,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub const MIN_RATIO: f64 = 0.05;
pub const MAX_RATIO: f64 = 0.95;

pub fn clamp_ratio(r: f64) -> f64 {
    if r.is_nan() {
        0.5
    } else {
        r.clamp(MIN_RATIO, MAX_RATIO)
    }
}

pub fn split_leaf(
    node: &mut Node,
    target: usize,
    vertical_divider: bool,
    ratio: f64,
    new_id: usize,
) -> bool {
    match node {
        Node::Leaf(id) => {
            if *id == target {
                let old = Node::Leaf(*id);
                *node = Node::Split {
                    vertical_divider,
                    ratio: clamp_ratio(ratio),
                    a: Box::new(old),
                    b: Box::new(Node::Leaf(new_id)),
                };
                true
            } else {
                false
            }
        }
        Node::Split { a, b, .. } => {
            if split_leaf(a, target, vertical_divider, ratio, new_id) {
                return true;
            }
            split_leaf(b, target, vertical_divider, ratio, new_id)
        }
    }
}

pub fn remove_leaf(node: &mut Node, target: usize) -> bool {
    match node {
        Node::Leaf(_) => false,
        Node::Split { a, b, .. } => {
            if let Node::Leaf(id) = **a {
                if id == target {
                    let sibling = (**b).clone();
                    *node = sibling;
                    return true;
                }
            }
            if let Node::Leaf(id) = **b {
                if id == target {
                    let sibling = (**a).clone();
                    *node = sibling;
                    return true;
                }
            }
            if remove_leaf(a, target) {
                return true;
            }
            remove_leaf(b, target)
        }
    }
}

pub fn leaves(node: &Node) -> Vec<usize> {
    match node {
        Node::Leaf(id) => vec![*id],
        Node::Split { a, b, .. } => {
            let mut v = leaves(a);
            v.extend(leaves(b));
            v
        }
    }
}

pub fn contains(node: &Node, id: usize) -> bool {
    match node {
        Node::Leaf(v) => *v == id,
        Node::Split { a, b, .. } => contains(a, id) || contains(b, id),
    }
}

/// The first leaf of the other side of the split that holds `id`.
/// None when `id` is unknown or the tree is a lone leaf.
pub fn heir(node: &Node, id: usize) -> Option<usize> {
    match node {
        Node::Leaf(_) => None,
        Node::Split { a, b, .. } => {
            if contains(a, id) {
                match heir(a, id) {
                    Some(h) => Some(h),
                    None => leaves(b).first().copied(),
                }
            } else if contains(b, id) {
                match heir(b, id) {
                    Some(h) => Some(h),
                    None => leaves(a).first().copied(),
                }
            } else {
                None
            }
        }
    }
}

/// Where a pane stood: the leaves of the part beside it, the split, and on which side it was.
#[derive(Clone, PartialEq, Debug)]
pub struct Spot {
    pub beside: Vec<usize>,
    pub vertical_divider: bool,
    pub ratio: f64,
    pub first: bool,
}

/// The spot of leaf `id`; None when it is the only one or not there.
pub fn spot(node: &Node, id: usize) -> Option<Spot> {
    match node {
        Node::Leaf(_) => None,
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            if let Node::Leaf(v) = **a {
                if v == id {
                    return Some(Spot {
                        beside: leaves(b),
                        vertical_divider: *vertical_divider,
                        ratio: *ratio,
                        first: true,
                    });
                }
            }
            if let Node::Leaf(v) = **b {
                if v == id {
                    return Some(Spot {
                        beside: leaves(a),
                        vertical_divider: *vertical_divider,
                        ratio: *ratio,
                        first: false,
                    });
                }
            }
            if contains(a, id) {
                spot(a, id)
            } else if contains(b, id) {
                spot(b, id)
            } else {
                None
            }
        }
    }
}

/// Put a new leaf back at a spot. False when no leaf of `beside` is left in the tree; then nothing changes.
pub fn put_back(node: &mut Node, spot: &Spot, new_id: usize) -> bool {
    let alive: Vec<usize> = spot
        .beside
        .iter()
        .copied()
        .filter(|x| contains(node, *x))
        .collect();
    if alive.is_empty() {
        return false;
    }
    put_back_rec(node, &alive, spot, new_id)
}

fn put_back_rec(node: &mut Node, alive: &[usize], spot: &Spot, new_id: usize) -> bool {
    if !alive.iter().all(|x| contains(node, *x)) {
        return false;
    }
    if let Node::Split { a, b, .. } = node {
        if alive.iter().all(|x| contains(a, *x)) {
            return put_back_rec(a, alive, spot, new_id);
        }
        if alive.iter().all(|x| contains(b, *x)) {
            return put_back_rec(b, alive, spot, new_id);
        }
    }
    let old = std::mem::replace(node, Node::Leaf(0));
    let new_leaf = Node::Leaf(new_id);
    *node = if spot.first {
        Node::Split {
            vertical_divider: spot.vertical_divider,
            ratio: clamp_ratio(spot.ratio),
            a: Box::new(new_leaf),
            b: Box::new(old),
        }
    } else {
        Node::Split {
            vertical_divider: spot.vertical_divider,
            ratio: clamp_ratio(spot.ratio),
            a: Box::new(old),
            b: Box::new(new_leaf),
        }
    };
    true
}

pub fn shape(node: &Node) -> String {
    match node {
        Node::Leaf(_) => "T".to_string(),
        Node::Split {
            vertical_divider,
            a,
            b,
            ..
        } => {
            let tag = if *vertical_divider { "H" } else { "V" };
            format!("{}({},{})", tag, shape(a), shape(b))
        }
    }
}

pub fn next_in_order(leaves: &[usize], cur: usize, delta: i32) -> Option<usize> {
    if leaves.is_empty() {
        return None;
    }
    let n = leaves.len() as i64;
    let pos = match leaves.iter().position(|id| *id == cur) {
        Some(p) => p as i64,
        None => return Some(leaves[0]),
    };
    let next = ((pos + delta as i64) % n + n) % n;
    Some(leaves[next as usize])
}

pub fn swap(node: &mut Node, x: usize, y: usize) -> bool {
    if x == y || !contains(node, x) || !contains(node, y) {
        return false;
    }
    swap_rec(node, x, y);
    true
}

fn swap_rec(node: &mut Node, x: usize, y: usize) {
    match node {
        Node::Leaf(id) => {
            if *id == x {
                *id = y;
            } else if *id == y {
                *id = x;
            }
        }
        Node::Split { a, b, .. } => {
            swap_rec(a, x, y);
            swap_rec(b, x, y);
        }
    }
}

pub fn turn(node: &mut Node) {
    match node {
        Node::Leaf(_) => {}
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            turn(a);
            turn(b);
            if *vertical_divider {
                // Side by side becomes stacked, a on top, same ratio.
                *vertical_divider = false;
            } else {
                // Stacked becomes side by side, old b left, old a right.
                let old_a = std::mem::replace(a, Box::new(Node::Leaf(0)));
                let old_b = std::mem::replace(b, Box::new(Node::Leaf(0)));
                *a = old_b;
                *b = old_a;
                *ratio = clamp_ratio(1.0 - *ratio);
                *vertical_divider = true;
            }
        }
    }
}

pub fn equalize(node: &mut Node) {
    match node {
        Node::Leaf(_) => {}
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            let d = *vertical_divider;
            let na = count_dir(a, d);
            let nb = count_dir(b, d);
            *ratio = clamp_ratio(na as f64 / (na + nb) as f64);
            equalize(a);
            equalize(b);
        }
    }
}

fn count_dir(node: &Node, vertical_divider: bool) -> usize {
    match node {
        Node::Leaf(_) => 1,
        Node::Split {
            vertical_divider: vd,
            a,
            b,
            ..
        } => {
            if *vd == vertical_divider {
                count_dir(a, vertical_divider) + count_dir(b, vertical_divider)
            } else {
                count_dir(a, vertical_divider).max(count_dir(b, vertical_divider))
            }
        }
    }
}

pub fn push(node: &mut Node, id: usize, dir: Dir, step: f64) -> bool {
    let mut path = Vec::new();
    if !find_path(node, id, &mut path) {
        return false;
    }
    let want_vertical = matches!(dir, Dir::Left | Dir::Right);
    let mut cur = &*node;
    let mut infos: Vec<(bool, f64, bool)> = Vec::with_capacity(path.len());
    for &bit in &path {
        match cur {
            Node::Split {
                vertical_divider,
                ratio,
                a,
                b,
            } => {
                infos.push((*vertical_divider, *ratio, bit));
                cur = if bit { b } else { a };
            }
            Node::Leaf(_) => break,
        }
    }
    let mut chosen: Option<usize> = None;
    for (i, (vd, _r, bit)) in infos.iter().enumerate().rev() {
        let side_ok = match dir {
            Dir::Right | Dir::Down => !*bit,
            Dir::Left | Dir::Up => *bit,
        };
        if *vd == want_vertical && side_ok {
            chosen = Some(i);
            break;
        }
    }
    if chosen.is_none() {
        for (i, (vd, _r, _bit)) in infos.iter().enumerate().rev() {
            if *vd == want_vertical {
                chosen = Some(i);
                break;
            }
        }
    }
    let idx = match chosen {
        Some(i) => i,
        None => return false,
    };
    let old = infos[idx].1;
    let delta = match dir {
        Dir::Right | Dir::Down => step,
        Dir::Left | Dir::Up => -step,
    };
    let new_ratio = clamp_ratio(old + delta);
    if new_ratio == old {
        return false;
    }
    set_ratio(node, &path[..idx], new_ratio)
}

fn find_path(node: &Node, id: usize, path: &mut Vec<bool>) -> bool {
    match node {
        Node::Leaf(v) => *v == id,
        Node::Split { a, b, .. } => {
            path.push(false);
            if find_path(a, id, path) {
                return true;
            }
            path.pop();
            path.push(true);
            if find_path(b, id, path) {
                return true;
            }
            path.pop();
            false
        }
    }
}

pub fn set_ratio(node: &mut Node, path: &[bool], ratio: f64) -> bool {
    if path.is_empty() {
        return match node {
            Node::Split { ratio: r, .. } => {
                *r = clamp_ratio(ratio);
                true
            }
            Node::Leaf(_) => false,
        };
    }
    match node {
        Node::Split { a, b, .. } => {
            let next = if path[0] { b } else { a };
            set_ratio(next, &path[1..], ratio)
        }
        Node::Leaf(_) => false,
    }
}

pub fn rects(node: &Node, area: Rect) -> Vec<(usize, Rect)> {
    match node {
        Node::Leaf(id) => vec![(*id, area)],
        Node::Split {
            vertical_divider,
            ratio,
            a,
            b,
        } => {
            let r = clamp_ratio(*ratio);
            let (ra, rb) = if *vertical_divider {
                let wa = area.w * r;
                let wb = area.w - wa;
                (
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: wa,
                        h: area.h,
                    },
                    Rect {
                        x: area.x + wa,
                        y: area.y,
                        w: wb,
                        h: area.h,
                    },
                )
            } else {
                let ha = area.h * r;
                let hb = area.h - ha;
                (
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: area.w,
                        h: ha,
                    },
                    Rect {
                        x: area.x,
                        y: area.y + ha,
                        w: area.w,
                        h: hb,
                    },
                )
            };
            let mut v = rects(a, ra);
            v.extend(rects(b, rb));
            v
        }
    }
}

pub fn neighbour(node: &Node, id: usize, dir: Dir) -> Option<usize> {
    let all = rects(
        node,
        Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
    );
    let our = match all.iter().find(|(pid, _)| *pid == id) {
        Some((_, r)) => *r,
        None => return None,
    };
    let tol = 1e-6;
    let mut best: Option<(f64, f64, usize)> = None;
    for (pid, cand) in &all {
        if *pid == id {
            continue;
        }
        let (on_side, dist, overlap) = match dir {
            Dir::Left => {
                let near = cand.x + cand.w;
                let on = near <= our.x + tol;
                let dist = (our.x - near).max(0.0);
                let overlap = (our.y + our.h).min(cand.y + cand.h) - our.y.max(cand.y);
                (on, dist, overlap)
            }
            Dir::Right => {
                let near = cand.x;
                let on = near >= our.x + our.w - tol;
                let dist = (near - (our.x + our.w)).max(0.0);
                let overlap = (our.y + our.h).min(cand.y + cand.h) - our.y.max(cand.y);
                (on, dist, overlap)
            }
            Dir::Up => {
                let near = cand.y + cand.h;
                let on = near <= our.y + tol;
                let dist = (our.y - near).max(0.0);
                let overlap = (our.x + our.w).min(cand.x + cand.w) - our.x.max(cand.x);
                (on, dist, overlap)
            }
            Dir::Down => {
                let near = cand.y;
                let on = near >= our.y + our.h - tol;
                let dist = (near - (our.y + our.h)).max(0.0);
                let overlap = (our.x + our.w).min(cand.x + cand.w) - our.x.max(cand.x);
                (on, dist, overlap)
            }
        };
        if !on_side || overlap <= tol {
            continue;
        }
        let better = match best {
            None => true,
            Some((bd, bo, _)) => dist < bd || (dist == bd && overlap > bo),
        };
        if better {
            best = Some((dist, overlap, *pid));
        }
    }
    best.map(|(_, _, pid)| pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9
    }

    fn approx_node(a: &Node, b: &Node) -> bool {
        match (a, b) {
            (Node::Leaf(x), Node::Leaf(y)) => x == y,
            (
                Node::Split {
                    vertical_divider: v1,
                    ratio: r1,
                    a: a1,
                    b: b1,
                },
                Node::Split {
                    vertical_divider: v2,
                    ratio: r2,
                    a: a2,
                    b: b2,
                },
            ) => v1 == v2 && approx(*r1, *r2) && approx_node(a1, a2) && approx_node(b1, b2),
            _ => false,
        }
    }

    fn area_sum(node: &Node) -> f64 {
        rects(
            node,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        )
        .iter()
        .map(|(_, r)| r.w * r.h)
        .sum()
    }

    #[test]
    fn clamp_ratio_works() {
        assert_eq!(clamp_ratio(f64::NAN), 0.5);
        assert_eq!(clamp_ratio(0.0), MIN_RATIO);
        assert_eq!(clamp_ratio(1.0), MAX_RATIO);
        assert_eq!(clamp_ratio(0.4), 0.4);
    }

    #[test]
    fn split_root() {
        let mut n = Node::Leaf(1);
        assert!(split_leaf(&mut n, 1, true, 0.5, 2));
        assert_eq!(shape(&n), "H(T,T)");
        assert_eq!(leaves(&n), vec![1, 2]);
    }

    #[test]
    fn split_nested() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(split_leaf(&mut n, 2, false, 0.5, 3));
        assert_eq!(shape(&n), "H(T,V(T,T))");
        assert_eq!(leaves(&n), vec![1, 2, 3]);
    }

    #[test]
    fn remove_first_child() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(remove_leaf(&mut n, 1));
        assert_eq!(shape(&n), "T");
        assert_eq!(leaves(&n), vec![2]);
    }

    #[test]
    fn remove_second_child() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(remove_leaf(&mut n, 2));
        assert_eq!(shape(&n), "T");
        assert_eq!(leaves(&n), vec![1]);
    }

    #[test]
    fn remove_nested() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        split_leaf(&mut n, 2, false, 0.5, 3);
        assert!(remove_leaf(&mut n, 2));
        assert_eq!(shape(&n), "H(T,T)");
        assert_eq!(leaves(&n), vec![1, 3]);
    }

    #[test]
    fn remove_lone_leaf_is_false() {
        let mut n = Node::Leaf(1);
        assert!(!remove_leaf(&mut n, 1));
        assert_eq!(shape(&n), "T");
        assert_eq!(leaves(&n), vec![1]);
    }

    #[test]
    fn contains_works() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(contains(&n, 1));
        assert!(contains(&n, 2));
        assert!(!contains(&n, 3));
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
        assert_eq!(next_in_order(&[1, 3, 2], 1, 1), Some(3));
        assert_eq!(next_in_order(&[1, 3, 2], 3, 1), Some(2));
    }

    #[test]
    fn next_in_order_negative_wraps() {
        assert_eq!(next_in_order(&[1, 3, 2], 1, -1), Some(2));
        assert_eq!(next_in_order(&[1, 3, 2], 2, -1), Some(3));
    }

    #[test]
    fn heir_is_sibling_first_leaf() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, false, 0.5, 3);
        split_leaf(&mut n, 1, true, 0.5, 2);
        // V(H(1,2),3)
        assert_eq!(heir(&n, 2), Some(1));
        assert_eq!(heir(&n, 3), Some(1));
        assert_eq!(heir(&n, 1), Some(2));

        let mut m = Node::Leaf(1);
        split_leaf(&mut m, 1, true, 0.5, 2);
        split_leaf(&mut m, 2, false, 0.5, 3);
        // H(1,V(2,3))
        assert_eq!(heir(&m, 1), Some(2));
        assert_eq!(heir(&m, 3), Some(2));
        assert_eq!(heir(&m, 2), Some(3));

        assert_eq!(heir(&Node::Leaf(1), 1), None);
        assert_eq!(heir(&m, 9), None);
    }

    #[test]
    fn swap_keeps_ratios() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.4, 2);
        split_leaf(&mut n, 2, false, 0.6, 3);
        let before = rects(
            &n,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        );
        assert!(swap(&mut n, 1, 3));
        assert_eq!(leaves(&n), vec![3, 2, 1]);
        let after = rects(
            &n,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        );
        let old1 = before.iter().find(|(id, _)| *id == 1).unwrap().1;
        let old3 = before.iter().find(|(id, _)| *id == 3).unwrap().1;
        let new1 = after.iter().find(|(id, _)| *id == 1).unwrap().1;
        let new3 = after.iter().find(|(id, _)| *id == 3).unwrap().1;
        assert_eq!(new3, old1);
        assert_eq!(new1, old3);
    }

    #[test]
    fn swap_unknown_and_same() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(!swap(&mut n, 1, 1));
        assert!(!swap(&mut n, 1, 9));
        assert_eq!(leaves(&n), vec![1, 2]);
    }

    #[test]
    fn turn_horizontal_and_vertical() {
        let mut h = Node::Leaf(1);
        split_leaf(&mut h, 1, true, 0.5, 2);
        turn(&mut h);
        assert_eq!(shape(&h), "V(T,T)");
        assert_eq!(leaves(&h), vec![1, 2]);

        let mut v = Node::Leaf(1);
        split_leaf(&mut v, 1, false, 0.5, 2);
        turn(&mut v);
        assert_eq!(shape(&v), "H(T,T)");
        assert_eq!(leaves(&v), vec![2, 1]);
    }

    #[test]
    fn turn_four_times_is_same() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.4, 2);
        split_leaf(&mut n, 2, false, 0.6, 3);
        let orig = n.clone();
        for _ in 0..4 {
            turn(&mut n);
        }
        assert!(approx_node(&n, &orig));
    }

    #[test]
    fn equalize_horizontal_nested() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.2, 2);
        split_leaf(&mut n, 2, true, 0.8, 3);
        equalize(&mut n);
        let rs = rects(
            &n,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        );
        for (_, r) in rs {
            assert!(approx(r.w, 1.0 / 3.0));
        }
    }

    #[test]
    fn equalize_mixed_directions() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.2, 2);
        split_leaf(&mut n, 2, false, 0.8, 3);
        equalize(&mut n);
        let rs = rects(
            &n,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
            },
        );
        let w1 = rs.iter().find(|(id, _)| *id == 1).unwrap().1.w;
        let w2 = rs.iter().find(|(id, _)| *id == 2).unwrap().1.w;
        assert!(approx(w1, 0.5));
        assert!(approx(w2, 0.5));
    }

    #[test]
    fn push_horizontal_borders() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(push(&mut n, 1, Dir::Right, 0.1));
        assert!(approx(rects(&n, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })[0].1.w, 0.6));
        assert!(push(&mut n, 2, Dir::Right, 0.1));
        assert!(approx(rects(&n, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })[0].1.w, 0.7));
        assert!(!push(&mut n, 1, Dir::Up, 0.1));
    }

    #[test]
    fn push_nested_borders() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        split_leaf(&mut n, 2, true, 0.5, 3);
        assert!(push(&mut n, 2, Dir::Left, 0.1));
        assert!(approx(rects(&n, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })[0].1.w, 0.4));
        assert!(push(&mut n, 2, Dir::Right, 0.1));
        assert!(approx(rects(&n, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })[0].1.w, 0.4));
        assert!(approx(rects(&n, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })[1].1.w, 0.36));
    }

    #[test]
    fn neighbour_basic() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        split_leaf(&mut n, 2, false, 0.5, 3);
        assert_eq!(neighbour(&n, 2, Dir::Left), Some(1));
        assert_eq!(neighbour(&n, 3, Dir::Up), Some(2));
        assert_eq!(neighbour(&n, 1, Dir::Left), None);
    }

    #[test]
    fn neighbour_larger_overlap() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        split_leaf(&mut n, 2, false, 0.3, 3);
        assert_eq!(neighbour(&n, 1, Dir::Right), Some(3));
    }

    #[test]
    fn unknown_ids_are_safe() {
        let mut n = Node::Leaf(1);
        split_leaf(&mut n, 1, true, 0.5, 2);
        assert!(!push(&mut n, 9, Dir::Right, 0.1));
        assert_eq!(neighbour(&n, 9, Dir::Left), None);
        assert!(!set_ratio(&mut n, &[false, true], 0.5));
    }

    #[test]
    fn spot_and_put_back_restore_each_leaf() {
        let mut base = Node::Leaf(1);
        split_leaf(&mut base, 1, false, 0.3, 2);
        split_leaf(&mut base, 2, true, 0.6, 3);
        assert_eq!(shape(&base), "V(T,H(T,T))");
        for id in [1usize, 2, 3] {
            let sp = spot(&base, id).expect("spot");
            let mut n = base.clone();
            assert!(remove_leaf(&mut n, id));
            assert!(put_back(&mut n, &sp, id));
            assert_eq!(shape(&n), shape(&base));
            assert_eq!(leaves(&n), leaves(&base));
            assert!(approx_node(&n, &base));
        }
    }

    #[test]
    fn spot_with_one_dead_leaf_still_finds_the_place() {
        let mut base = Node::Leaf(1);
        split_leaf(&mut base, 1, false, 0.3, 2);
        split_leaf(&mut base, 2, true, 0.6, 3);
        let sp = spot(&base, 1).expect("spot");
        let mut n = base.clone();
        assert!(remove_leaf(&mut n, 1));
        assert!(remove_leaf(&mut n, 3));
        assert_eq!(shape(&n), "T");
        assert!(put_back(&mut n, &sp, 1));
        assert_eq!(shape(&n), "V(T,T)");
        assert_eq!(leaves(&n), vec![1, 2]);
    }

    #[test]
    fn put_back_all_dead_is_false() {
        let mut base = Node::Leaf(1);
        split_leaf(&mut base, 1, false, 0.3, 2);
        split_leaf(&mut base, 2, true, 0.6, 3);
        let sp = spot(&base, 1).expect("spot");
        let mut n = Node::Leaf(9);
        let before = n.clone();
        assert!(!put_back(&mut n, &sp, 1));
        assert!(approx_node(&n, &before));
    }

    #[test]
    fn single_leaf_has_no_spot() {
        assert_eq!(spot(&Node::Leaf(1), 1), None);
    }

    #[test]
    fn random_trees_keep_invariants() {
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 33) as u32
        };
        for _ in 0..200 {
            let mut n = Node::Leaf(1);
            let mut next_id = 2usize;
            let splits = (next() % 6) as usize;
            for _ in 0..splits {
                let ids = leaves(&n);
                let target = ids[(next() as usize) % ids.len()];
                let vd = next() % 2 == 0;
                let ratio = (next() % 100) as f64 / 100.0;
                split_leaf(&mut n, target, vd, ratio, next_id);
                next_id += 1;
            }
            let before = leaves(&n);
            let mut copy = n.clone();
            if before.len() >= 2 {
                let x = before[0];
                let y = before[before.len() - 1];
                swap(&mut copy, x, y);
                let mut s = leaves(&copy);
                s.sort_unstable();
                let mut b = before.clone();
                b.sort_unstable();
                assert_eq!(s, b);
                assert!(approx(area_sum(&copy), 1.0));
            }
            let mut copy = n.clone();
            turn(&mut copy);
            let mut s = leaves(&copy);
            s.sort_unstable();
            let mut b = before.clone();
            b.sort_unstable();
            assert_eq!(s, b);
            assert!(approx(area_sum(&copy), 1.0));

            let mut copy = n.clone();
            equalize(&mut copy);
            let mut s = leaves(&copy);
            s.sort_unstable();
            let mut b = before.clone();
            b.sort_unstable();
            assert_eq!(s, b);
            assert!(approx(area_sum(&copy), 1.0));

            let mut copy = n.clone();
            let id = before[0];
            let dir = match next() % 4 {
                0 => Dir::Left,
                1 => Dir::Right,
                2 => Dir::Up,
                _ => Dir::Down,
            };
            push(&mut copy, id, dir, 0.05);
            let mut s = leaves(&copy);
            s.sort_unstable();
            let mut b = before.clone();
            b.sort_unstable();
            assert_eq!(s, b);
            assert!(approx(area_sum(&copy), 1.0));
        }
    }
}
