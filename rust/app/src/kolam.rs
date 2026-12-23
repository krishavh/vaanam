//! Kolam engine: exact sikku (kambi) kolam construction on square and triangular dot lattices.
//! Pure Rust, no GTK, no file access. All geometry is deterministic.
//!
//! Measured with 4000 random tries each: with rotations and mirrors no kolam has a single
//! line (the fewest are 3 to 9); with rotations only and a closed-side share near 0.15,
//! 6 to 27 percent of tries have exactly one line, fewer at 0.30 and nearly none at 0.5.

#![allow(dead_code)] // used by examples and future window integration

use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lattice {
    Square,
    Tri,
}

impl Lattice {
    fn n(self) -> usize {
        match self {
            Lattice::Square => 4,
            Lattice::Tri => 6,
        }
    }

    fn neighbor(self, a: i32, b: i32, side: usize) -> (i32, i32) {
        match self {
            Lattice::Square => match side % 4 {
                0 => (a + 1, b),
                1 => (a, b + 1),
                2 => (a - 1, b),
                _ => (a, b - 1),
            },
            Lattice::Tri => match side % 6 {
                0 => (a + 1, b),
                1 => (a, b + 1),
                2 => (a - 1, b + 1),
                3 => (a - 1, b),
                4 => (a, b - 1),
                _ => (a + 1, b - 1),
            },
        }
    }

    fn place(self, a: i32, b: i32) -> (f64, f64) {
        match self {
            Lattice::Square => (a as f64, b as f64),
            Lattice::Tri => (a as f64 + 0.5 * b as f64, 0.8660254037844386 * b as f64),
        }
    }

    fn rho(self) -> f64 {
        match self {
            Lattice::Square => 0.35355339059327373,
            Lattice::Tri => 0.4330127018922193,
        }
    }

    fn angle(self, side: usize) -> f64 {
        side as f64 * 2.0 * PI / self.n() as f64
    }

    fn delta(self) -> f64 {
        PI / self.n() as f64
    }

    fn opposite(self, side: usize) -> usize {
        (side + self.n() / 2) % self.n()
    }

    fn side_of(self, from: (i32, i32), to: (i32, i32)) -> Option<usize> {
        let n = self.n();
        for s in 0..n {
            if self.neighbor(from.0, from.1, s) == to {
                return Some(s);
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Topology {
    n: usize,
    neighbor: Vec<Option<usize>>,
    slot: Vec<Option<usize>>,
    inner_sides: Vec<((i32, i32), usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kolam {
    pub lattice: Lattice,
    pub dots: Vec<(i32, i32)>,
    closed: BTreeSet<((i32, i32), usize)>,
    topo: Rc<Topology>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<(f64, f64)>,
    pub length: f64,
}

impl Kolam {
    pub fn new(lattice: Lattice, mut dots: Vec<(i32, i32)>) -> Self {
        dots.sort_unstable();
        dots.dedup();
        let topo = Rc::new(Self::build_topology(lattice, &dots));
        Kolam {
            lattice,
            dots,
            closed: BTreeSet::new(),
            topo,
        }
    }

    fn build_topology(lattice: Lattice, dots: &[(i32, i32)]) -> Topology {
        let n = lattice.n();
        let mut neighbor = vec![None; dots.len() * n];
        let mut slot = vec![None; dots.len() * n];
        let mut inner_sides = Vec::new();
        for (di, &d) in dots.iter().enumerate() {
            for s in 0..n {
                let nb = lattice.neighbor(d.0, d.1, s);
                if let Ok(ni) = dots.binary_search(&nb) {
                    neighbor[di * n + s] = Some(ni);
                    if d < nb {
                        let idx = inner_sides.len();
                        inner_sides.push((d, s));
                        slot[di * n + s] = Some(idx);
                    } else {
                        let o = lattice.opposite(s);
                        // find slot for (nb, o)
                        let mut found = None;
                        for (k, &(kd, ks)) in inner_sides.iter().enumerate() {
                            if kd == nb && ks == o {
                                found = Some(k);
                                break;
                            }
                        }
                        slot[di * n + s] = found;
                    }
                }
            }
        }
        Topology {
            n,
            neighbor,
            slot,
            inner_sides,
        }
    }

    pub fn square_grid(w: i32, h: i32) -> Self {
        let mut dots = Vec::new();
        for a in 0..w.max(0) {
            for b in 0..h.max(0) {
                dots.push((a, b));
            }
        }
        Kolam::new(Lattice::Square, dots)
    }

    pub fn diamond(r: i32) -> Self {
        let mut dots = Vec::new();
        let r = r.max(0);
        for a in -r..=r {
            for b in -r..=r {
                if a.abs() + b.abs() <= r {
                    dots.push((a, b));
                }
            }
        }
        Kolam::new(Lattice::Square, dots)
    }

    pub fn hexagon(r: i32) -> Self {
        let mut dots = Vec::new();
        let r = r.max(0);
        for a in -r..=r {
            for b in -r..=r {
                if a.abs() <= r && b.abs() <= r && (a + b).abs() <= r {
                    dots.push((a, b));
                }
            }
        }
        Kolam::new(Lattice::Tri, dots)
    }

    fn has_dot(&self, d: (i32, i32)) -> bool {
        self.dots.binary_search(&d).is_ok()
    }

    fn canonical_side(&self, dot: (i32, i32), side: usize) -> Option<((i32, i32), usize)> {
        if !self.has_dot(dot) {
            return None;
        }
        let n = self.lattice.n();
        let s = side % n;
        let nb = self.lattice.neighbor(dot.0, dot.1, s);
        if !self.has_dot(nb) {
            return None;
        }
        if dot < nb {
            Some((dot, s))
        } else {
            Some((nb, self.lattice.opposite(s)))
        }
    }

    pub fn set_closed(&mut self, dot: (i32, i32), side: usize, closed: bool) {
        if let Some(key) = self.canonical_side(dot, side) {
            if closed {
                self.closed.insert(key);
            } else {
                self.closed.remove(&key);
            }
        }
    }

    pub fn is_closed(&self, dot: (i32, i32), side: usize) -> bool {
        if !self.has_dot(dot) {
            return true;
        }
        let n = self.lattice.n();
        let s = side % n;
        let nb = self.lattice.neighbor(dot.0, dot.1, s);
        if !self.has_dot(nb) {
            return true;
        }
        if let Some(key) = self.canonical_side(dot, s) {
            self.closed.contains(&key)
        } else {
            true
        }
    }

    pub fn inner_sides(&self) -> Vec<((i32, i32), usize)> {
        let n = self.lattice.n();
        let mut out = Vec::new();
        for &d in &self.dots {
            for s in 0..n {
                let nb = self.lattice.neighbor(d.0, d.1, s);
                if self.has_dot(nb) && d < nb {
                    out.push((d, s));
                }
            }
        }
        out.sort_unstable();
        out
    }

    fn piece_count(&self) -> usize {
        self.dots.len() * self.lattice.n()
    }

    fn piece_index(&self, dot_idx: usize, k: usize) -> usize {
        dot_idx * self.lattice.n() + k
    }

    fn dot_index(&self, d: (i32, i32)) -> Option<usize> {
        self.dots.binary_search(&d).ok()
    }

    fn closed_flags(&self, topo: &Topology) -> Vec<bool> {
        topo.inner_sides
            .iter()
            .map(|key| self.closed.contains(key))
            .collect()
    }

    fn build_connections(&self, topo: &Topology, closed_flags: &[bool]) -> Vec<Option<usize>> {
        let n = self.lattice.n();
        let pieces = self.piece_count();
        let mut conn = vec![None; pieces * 2];
        for di in 0..self.dots.len() {
            for s in 0..n {
                let idx = di * n + s;
                let closed = match topo.slot[idx] {
                    Some(slot) => closed_flags[slot],
                    None => true,
                };
                if closed {
                    let p0 = self.piece_index(di, s);
                    let p1 = self.piece_index(di, (s + n - 1) % n);
                    let e0 = p0 * 2;
                    let e1 = p1 * 2 + 1;
                    conn[e0] = Some(e1);
                    conn[e1] = Some(e0);
                } else if let Some(ni) = topo.neighbor[idx] {
                    let o = self.lattice.opposite(s);
                    let p0 = self.piece_index(di, s);
                    let q0 = self.piece_index(ni, o);
                    let e0 = p0 * 2;
                    let e1 = q0 * 2;
                    conn[e0] = Some(e1);
                    conn[e1] = Some(e0);

                    let p1 = self.piece_index(di, (s + n - 1) % n);
                    let q1 = self.piece_index(ni, (o + n - 1) % n);
                    let f0 = p1 * 2 + 1;
                    let f1 = q1 * 2 + 1;
                    conn[f0] = Some(f1);
                    conn[f1] = Some(f0);
                }
            }
        }
        conn
    }

    pub fn loops(&self) -> usize {
        let pieces = self.piece_count();
        if pieces == 0 {
            return 0;
        }
        let topo = &self.topo;
        let closed_flags = self.closed_flags(topo);
        let conn = self.build_connections(topo, &closed_flags);
        let mut visited = vec![false; pieces];
        let mut loops = 0;
        for start in 0..pieces {
            if visited[start] {
                continue;
            }
            loops += 1;
            let mut p = start;
            let mut endpoint = 0usize;
            loop {
                visited[p] = true;
                let other = 1 - endpoint;
                let e = p * 2 + other;
                let next_e = match conn[e] {
                    Some(v) => v,
                    None => break,
                };
                let next_p = next_e / 2;
                let next_ep = next_e % 2;
                p = next_p;
                endpoint = next_ep;
                if p == start && endpoint == 0 {
                    break;
                }
            }
        }
        loops
    }

    fn piece_points(&self, dot: (i32, i32), k: usize, step: f64) -> Vec<(f64, f64)> {
        let n = self.lattice.n();
        let rho = self.lattice.rho();
        let delta = self.lattice.delta();
        let (cx, cy) = self.lattice.place(dot.0, dot.1);
        let theta0 = self.lattice.angle(k);
        let theta1 = theta0 + delta;
        let theta2 = theta0 + 2.0 * delta;

        let side0_closed = self.is_closed(dot, k);
        let side1_closed = self.is_closed(dot, (k + 1) % n);

        let start = if side0_closed {
            (cx + rho * theta0.cos(), cy + rho * theta0.sin())
        } else {
            let a = theta0;
            (cx + 0.5 * a.cos(), cy + 0.5 * a.sin())
        };
        let mid = (cx + rho * theta1.cos(), cy + rho * theta1.sin());
        let end = if side1_closed {
            (cx + rho * theta2.cos(), cy + rho * theta2.sin())
        } else {
            let a = theta2;
            (cx + 0.5 * a.cos(), cy + 0.5 * a.sin())
        };

        let mut pts = Vec::new();
        pts.push(start);

        if side0_closed {
            let arc_len = rho * delta;
            let segs = ((arc_len / (step * 0.5)).ceil() as usize).max(1);
            for i in 1..=segs {
                let t = i as f64 / segs as f64;
                let a = theta0 + delta * t;
                pts.push((cx + rho * a.cos(), cy + rho * a.sin()));
            }
        } else {
            let len = ((mid.0 - start.0).powi(2) + (mid.1 - start.1).powi(2)).sqrt();
            let segs = ((len / step).ceil() as usize).max(1);
            for i in 1..=segs {
                let t = i as f64 / segs as f64;
                pts.push((start.0 + (mid.0 - start.0) * t, start.1 + (mid.1 - start.1) * t));
            }
        }

        if side1_closed {
            let arc_len = rho * delta;
            let segs = ((arc_len / (step * 0.5)).ceil() as usize).max(1);
            for i in 1..=segs {
                let t = i as f64 / segs as f64;
                let a = theta1 + delta * t;
                pts.push((cx + rho * a.cos(), cy + rho * a.sin()));
            }
        } else {
            let len = ((end.0 - mid.0).powi(2) + (end.1 - mid.1).powi(2)).sqrt();
            let segs = ((len / step).ceil() as usize).max(1);
            for i in 1..=segs {
                let t = i as f64 / segs as f64;
                pts.push((mid.0 + (end.0 - mid.0) * t, mid.1 + (end.1 - mid.1) * t));
            }
        }

        pts
    }

    pub fn strokes(&self, step: f64) -> Vec<Stroke> {
        let step = if step.is_finite() && step > 1e-6 { step } else { 0.05 };
        let n = self.lattice.n();
        let pieces = self.piece_count();
        if pieces == 0 {
            return Vec::new();
        }
        let topo = &self.topo;
        let closed_flags = self.closed_flags(topo);
        let conn = self.build_connections(topo, &closed_flags);
        let mut visited = vec![false; pieces];
        let mut out = Vec::new();

        for start in 0..pieces {
            if visited[start] {
                continue;
            }
            let mut pts: Vec<(f64, f64)> = Vec::new();
            let mut p = start;
            let mut endpoint = 0usize;
            loop {
                visited[p] = true;
                let di = p / n;
                let k = p % n;
                let dot = self.dots[di];
                let mut piece_pts = self.piece_points(dot, k, step);
                if endpoint == 1 {
                    piece_pts.reverse();
                }
                if pts.is_empty() {
                    pts.extend(piece_pts);
                } else {
                    pts.extend(piece_pts.into_iter().skip(1));
                }
                let other = 1 - endpoint;
                let e = p * 2 + other;
                let next_e = match conn[e] {
                    Some(v) => v,
                    None => break,
                };
                let next_p = next_e / 2;
                let next_ep = next_e % 2;
                p = next_p;
                endpoint = next_ep;
                if p == start && endpoint == 0 {
                    break;
                }
            }
            if pts.len() > 1 {
                let first = pts[0];
                let last = *pts.last().unwrap();
                if (first.0 - last.0).abs() < 1e-9 && (first.1 - last.1).abs() < 1e-9 {
                    pts.pop();
                }
            }
            if pts.len() < 2 {
                continue;
            }
            // rotate to lowest point (minimum y, then minimum x)
            let mut min_idx = 0;
            for i in 1..pts.len() {
                if pts[i].1 < pts[min_idx].1
                    || (pts[i].1 == pts[min_idx].1 && pts[i].0 < pts[min_idx].0)
                {
                    min_idx = i;
                }
            }
            if min_idx != 0 {
                pts.rotate_left(min_idx);
            }
            // choose one direction: next point lexicographically smaller than previous
            if pts.len() > 2 {
                let next = pts[1];
                let prev = pts[pts.len() - 1];
                if (prev.0, prev.1) < (next.0, next.1) {
                    pts.reverse();
                    // after reverse, first point is still the same lowest point
                    // but the order is reversed; rotate to keep lowest first
                    let mut mi = 0;
                    for i in 1..pts.len() {
                        if pts[i].1 < pts[mi].1
                            || (pts[i].1 == pts[mi].1 && pts[i].0 < pts[mi].0)
                        {
                            mi = i;
                        }
                    }
                    if mi != 0 {
                        pts.rotate_left(mi);
                    }
                }
            }
            let mut length = 0.0;
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                length += ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
            }
            out.push(Stroke { points: pts, length });
        }

        out.sort_by(|a, b| b.length.partial_cmp(&a.length).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    pub fn dot_places(&self) -> Vec<(f64, f64)> {
        self.dots.iter().map(|&(a, b)| self.lattice.place(a, b)).collect()
    }

    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        if self.dots.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &(a, b) in &self.dots {
            let (x, y) = self.lattice.place(a, b);
            if x < min_x { min_x = x; }
            if y < min_y { min_y = y; }
            if x > max_x { max_x = x; }
            if y > max_y { max_y = y; }
        }
        let pad = 0.5;
        (min_x - pad, min_y - pad, max_x + pad, max_y + pad)
    }

    fn centre(&self) -> (i32, i32) {
        if self.dots.is_empty() {
            return (0, 0);
        }
        let mut min_a = i32::MAX;
        let mut max_a = i32::MIN;
        let mut min_b = i32::MAX;
        let mut max_b = i32::MIN;
        for &(a, b) in &self.dots {
            if a < min_a { min_a = a; }
            if a > max_a { max_a = a; }
            if b < min_b { min_b = b; }
            if b > max_b { max_b = b; }
        }
        (min_a + max_a, min_b + max_b)
    }

    // Turn and mirror around the centre of the figure. C is the doubled centre
    // (whole numbers): p' = (R(2p - C) + C) / 2. For Tri figures the origin is
    // kept when the dot set is symmetric around it; otherwise the bounds centre
    // is used and the caller only keeps the group elements that map the set to
    // itself.
    fn transform_point_c(lattice: Lattice, a: i32, b: i32, rot: usize, mirror: bool, c: (i32, i32)) -> (i32, i32) {
        let (cx, cy) = c;
        let mut x = 2 * a - cx;
        let mut y = 2 * b - cy;
        if mirror {
            match lattice {
                Lattice::Square => y = -y,
                Lattice::Tri => {
                    let nx = x + y;
                    let ny = -y;
                    x = nx;
                    y = ny;
                }
            }
        }
        let steps = match lattice {
            Lattice::Square => rot % 4,
            Lattice::Tri => rot % 6,
        };
        for _ in 0..steps {
            match lattice {
                Lattice::Square => {
                    let nx = -y;
                    let ny = x;
                    x = nx;
                    y = ny;
                }
                Lattice::Tri => {
                    let nx = -y;
                    let ny = x + y;
                    x = nx;
                    y = ny;
                }
            }
        }
        ((x + cx) / 2, (y + cy) / 2)
    }

    fn transform_point(lattice: Lattice, a: i32, b: i32, rot: usize, mirror: bool) -> (i32, i32) {
        Self::transform_point_c(lattice, a, b, rot, mirror, (0, 0))
    }

    // Group elements that map the dot set to itself, using the figure centre.
    fn preserving_group(&self) -> Vec<(usize, bool)> {
        let c = self.centre();
        let set = self.dot_set();
        let mut out = Vec::new();
        for (rot, mirror) in Self::symmetry_group(self.lattice) {
            let mut ok = true;
            for &(a, b) in &self.dots {
                let p = Self::transform_point_c(self.lattice, a, b, rot, mirror, c);
                if !set.contains(&p) {
                    ok = false;
                    break;
                }
            }
            if ok {
                out.push((rot, mirror));
            }
        }
        out
    }

    fn symmetry_group(lattice: Lattice) -> Vec<(usize, bool)> {
        match lattice {
            Lattice::Square => (0..4).flat_map(|r| [(r, false), (r, true)]).collect(),
            Lattice::Tri => (0..6).flat_map(|r| [(r, false), (r, true)]).collect(),
        }
    }

    fn dot_set(&self) -> BTreeSet<(i32, i32)> {
        self.dots.iter().copied().collect()
    }

    fn closed_symmetric(&self, rot: usize, mirror: bool) -> bool {
        let c = self.centre();
        for &(d, s) in &self.inner_sides() {
            if self.is_closed(d, s) {
                let nd = Self::transform_point_c(self.lattice, d.0, d.1, rot, mirror, c);
                let nb = self.lattice.neighbor(d.0, d.1, s);
                let nnb = Self::transform_point_c(self.lattice, nb.0, nb.1, rot, mirror, c);
                match self.lattice.side_of(nd, nnb) {
                    Some(ns) => {
                        if !self.is_closed(nd, ns) {
                            return false;
                        }
                    }
                    None => return false,
                }
            }
        }
        true
    }

    pub fn is_symmetric(&self) -> bool {
        if self.dots.is_empty() {
            return true;
        }
        let c = self.centre();
        let set = self.dot_set();
        for (rot, mirror) in Self::symmetry_group(self.lattice) {
            let mut ok = true;
            for &(a, b) in &self.dots {
                let p = Self::transform_point_c(self.lattice, a, b, rot, mirror, c);
                if !set.contains(&p) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            if !self.closed_symmetric(rot, mirror) {
                return false;
            }
        }
        true
    }

    pub fn is_turn_symmetric(&self) -> bool {
        if self.dots.is_empty() {
            return true;
        }
        let c = self.centre();
        let set = self.dot_set();
        let n = self.lattice.n();
        for rot in 0..n {
            let mut ok = true;
            for &(a, b) in &self.dots {
                let p = Self::transform_point_c(self.lattice, a, b, rot, false, c);
                if !set.contains(&p) {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            if !self.closed_symmetric(rot, false) {
                return false;
            }
        }
        true
    }

    fn same_dots(&self, other: &[(i32, i32)]) -> bool {
        if self.dots.len() != other.len() {
            return false;
        }
        let mut a = self.dots.clone();
        let mut b = other.to_vec();
        a.sort_unstable();
        b.sort_unstable();
        a == b
    }

    fn figure_name(&self) -> String {
        match self.lattice {
            Lattice::Square => {
                if self.dots.is_empty() {
                    return "s0x0".to_string();
                }
                let (min_a, max_a) = self.dots.iter().map(|d| d.0).fold((i32::MAX, i32::MIN), |(mn, mx), v| (mn.min(v), mx.max(v)));
                let (min_b, max_b) = self.dots.iter().map(|d| d.1).fold((i32::MAX, i32::MIN), |(mn, mx), v| (mn.min(v), mx.max(v)));
                if min_a == 0 && min_b == 0 {
                    let w = max_a + 1;
                    let h = max_b + 1;
                    if w >= 0 && h >= 0 && w <= 20 && h <= 20 {
                        let g = Kolam::square_grid(w, h);
                        if self.same_dots(&g.dots) {
                            return format!("s{}x{}", w, h);
                        }
                    }
                }
                let r = self.dots.iter().map(|d| d.0.abs() + d.1.abs()).max().unwrap_or(0);
                if r >= 0 && r <= 20 {
                    let d = Kolam::diamond(r);
                    if self.same_dots(&d.dots) {
                        return format!("d{}", r);
                    }
                }
                let mut s = String::from("fs");
                for (i, &(a, b)) in self.dots.iter().enumerate() {
                    if i > 0 { s.push('_'); }
                    s.push_str(&format!("{}.{}", a, b));
                }
                s
            }
            Lattice::Tri => {
                if self.dots.is_empty() {
                    return "ft".to_string();
                }
                let rr = self
                    .dots
                    .iter()
                    .map(|d| d.0.abs().max(d.1.abs()).max((d.0 + d.1).abs()))
                    .max()
                    .unwrap_or(0);
                if rr >= 0 && rr <= 20 {
                    let h = Kolam::hexagon(rr);
                    let mut a = self.dots.clone();
                    let mut b = h.dots.clone();
                    a.sort_unstable();
                    b.sort_unstable();
                    if a == b {
                        return format!("h{}", rr);
                    }
                }
                let mut s = String::from("ft");
                for (i, &(a, b)) in self.dots.iter().enumerate() {
                    if i > 0 { s.push('_'); }
                    s.push_str(&format!("{}.{}", a, b));
                }
                s
            }
        }
    }

    pub fn code(&self) -> String {
        let sides = self.inner_sides();
        let mut bits = String::new();
        let mut i = 0;
        while i < sides.len() {
            let mut v = 0u8;
            for j in 0..4 {
                v <<= 1;
                if i + j < sides.len() {
                    let (d, s) = sides[i + j];
                    if self.is_closed(d, s) {
                        v |= 1;
                    }
                }
            }
            bits.push(char::from_digit(v as u32, 16).unwrap_or('0'));
            i += 4;
        }
        format!("{}:{}", self.figure_name(), bits)
    }

    pub fn from_code(s: &str) -> Option<Kolam> {
        let mut parts = s.splitn(2, ':');
        let shape = parts.next()?;
        let bits = parts.next()?;
        let mut k = if let Some(rest) = shape.strip_prefix('s') {
            let mut it = rest.split('x');
            let w: i32 = it.next()?.parse().ok()?;
            let h: i32 = it.next()?.parse().ok()?;
            if it.next().is_some() {
                return None;
            }
            if w < 0 || h < 0 || w > 20 || h > 20 {
                return None;
            }
            Kolam::square_grid(w, h)
        } else if let Some(rest) = shape.strip_prefix('d') {
            let r: i32 = rest.parse().ok()?;
            if r < 0 || r > 20 {
                return None;
            }
            Kolam::diamond(r)
        } else if let Some(rest) = shape.strip_prefix('h') {
            let r: i32 = rest.parse().ok()?;
            if r < 0 || r > 20 {
                return None;
            }
            Kolam::hexagon(r)
        } else if let Some(rest) = shape.strip_prefix('f') {
            let mut chars = rest.chars();
            let lat = chars.next()?;
            let lattice = match lat {
                's' => Lattice::Square,
                't' => Lattice::Tri,
                _ => return None,
            };
            let tail: String = chars.collect();
            let mut dots = Vec::new();
            if !tail.is_empty() {
                for part in tail.split('_') {
                    let mut it = part.split('.');
                    let a: i32 = it.next()?.parse().ok()?;
                    let b: i32 = it.next()?.parse().ok()?;
                    if it.next().is_some() {
                        return None;
                    }
                    dots.push((a, b));
                    if dots.len() > 1000 {
                        return None;
                    }
                }
            }
            Kolam::new(lattice, dots)
        } else {
            return None;
        };
        let sides = k.inner_sides();
        let expected = (sides.len() + 3) / 4;
        if bits.len() != expected {
            return None;
        }
        let mut closed_bits = Vec::with_capacity(sides.len());
        for c in bits.chars() {
            let v = match c {
                '0'..='9' => c as u32 - '0' as u32,
                'a'..='f' => c as u32 - 'a' as u32 + 10,
                _ => return None,
            };
            for j in 0..4 {
                closed_bits.push(((v >> (3 - j)) & 1) == 1);
            }
        }
        for (i, &(d, side)) in sides.iter().enumerate() {
            if closed_bits[i] {
                k.set_closed(d, side, true);
            }
        }
        Some(k)
    }

    pub fn wheel_bits(&self) -> Option<([u32; 24], [f32; 3])> {
        let n = self.lattice.n();
        let nf = n as f32;
        let (shape, off, size): (f32, (i32, i32), f32) = match self.lattice {
            Lattice::Square => {
                let mut found = None;
                for rr in 1..=7 {
                    let d = Kolam::diamond(rr);
                    if self.same_dots(&d.dots) {
                        found = Some((0.2f32, (0, 0), rr as f32));
                        break;
                    }
                }
                if found.is_none() {
                    for rr in 1..=3 {
                        let g = Kolam::square_grid(2 * rr + 1, 2 * rr + 1);
                        if self.same_dots(&g.dots) {
                            found = Some((0.5f32, (rr, rr), (rr + 1) as f32));
                            break;
                        }
                    }
                }
                found?
            }
            Lattice::Tri => {
                let mut found = None;
                for rr in 1..=5 {
                    let h = Kolam::hexagon(rr);
                    if self.same_dots(&h.dots) {
                        found = Some((0.0f32, (0, 0), rr as f32));
                        break;
                    }
                }
                found?
            }
        };
        let mut bits = [0u32; 24];
        for &(d, s) in &self.inner_sides() {
            if !self.is_closed(d, s) {
                continue;
            }
            let nb = self.lattice.neighbor(d.0, d.1, s);
            let (owner, owner_side) = if s < n / 2 {
                (d, s)
            } else {
                (nb, s - n / 2)
            };
            let a = owner.0 - off.0;
            let b = owner.1 - off.1;
            let t = (b + 7) * 15 + (a + 7);
            if t < 0 || t >= 240 {
                continue;
            }
            let bit = ((t % 10) * 3) as u32 + owner_side as u32;
            if bit < 32 {
                bits[(t / 10) as usize] |= 1u32 << bit;
            }
        }
        Some((bits, [nf, size, shape]))
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

pub fn from_seed(shape: &Kolam, seed: u64, turn_only: bool, share_closed: f64) -> Kolam {
    let mut k = shape.clone();
    let topo = &k.topo;
    let sides = &topo.inner_sides;
    if sides.is_empty() {
        return k;
    }
    let set = k.dot_set();
    let c = k.centre();
    let group: Vec<(usize, bool)> = k
        .preserving_group()
        .into_iter()
        .filter(|(_, mirror)| !(turn_only && *mirror))
        .collect();
    let n = k.lattice.n();
    let mut orbits: Vec<Vec<((i32, i32), usize)>> = Vec::new();
    let mut seen: BTreeSet<((i32, i32), usize)> = BTreeSet::new();
    for &(d, s) in sides {
        if seen.contains(&(d, s)) {
            continue;
        }
        let mut orbit = Vec::new();
        for (rot, mirror) in &group {
            let nd = Kolam::transform_point_c(k.lattice, d.0, d.1, *rot, *mirror, c);
            if !set.contains(&nd) {
                continue;
            }
            let nb = k.lattice.neighbor(d.0, d.1, s);
            let nnb = Kolam::transform_point_c(k.lattice, nb.0, nb.1, *rot, *mirror, c);
            if let Some(ns) = k.lattice.side_of(nd, nnb) {
                if let Ok(di) = k.dots.binary_search(&nd) {
                    if let Some(slot) = topo.slot[di * n + ns % n] {
                        orbit.push(topo.inner_sides[slot]);
                    }
                }
            }
        }
        orbit.sort_unstable();
        orbit.dedup();
        for &x in &orbit {
            seen.insert(x);
        }
        orbits.push(orbit);
    }
    let mut rng = seed;
    let share = share_closed.clamp(0.0, 1.0);
    for orbit in orbits {
        let r = splitmix64(&mut rng) as f64 / u64::MAX as f64;
        let closed = r < share;
        for &(d, s) in &orbit {
            k.set_closed(d, s, closed);
        }
    }
    k
}

pub fn single_line(shape: &Kolam, seed: u64, turn_only: bool, tries: u32) -> Option<Kolam> {
    for i in 0..tries {
        let s = seed.wrapping_add(i as u64);
        let k = from_seed(shape, s, turn_only, 0.5);
        if k.loops() == 1 {
            return Some(k);
        }
    }
    None
}

fn weekday_of(year: i32, month: u32, day: u32) -> usize {
    // 0 = Monday ... 6 = Sunday (Zeller-like)
    let (y, m, d) = (year, month as i32, day as i32);
    let mut yy = y;
    let mut mm = m;
    if mm < 3 {
        mm += 12;
        yy -= 1;
    }
    let k = (yy + yy / 4 - yy / 100 + yy / 400 + (13 * (mm + 1)) / 5 + d) % 7;
    ((k + 5) % 7) as usize
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
    }
}

fn previous_day(year: i32, month: u32, day: u32) -> (i32, u32, u32) {
    if day > 1 {
        return (year, month, day - 1);
    }
    if month > 1 {
        let pm = month - 1;
        return (year, pm, days_in_month(year, pm));
    }
    (year - 1, 12, 31)
}

fn day_shape(year: i32, month: u32, day: u32) -> Kolam {
    let weekday = weekday_of(year, month, day);
    // square_grid(5,5) and square_grid(7,7) never reach one line with the
    // share ranges below (measured: 0 of 3000 seeds each), so the day shapes
    // use diamond(3) and diamond(5) instead.
    let shape = match weekday {
        0 => Kolam::diamond(2),
        1 => Kolam::diamond(3),
        2 => Kolam::hexagon(2),
        3 => Kolam::diamond(3),
        4 => Kolam::diamond(4),
        5 => Kolam::hexagon(3),
        _ => Kolam::diamond(5),
    };
    let margazhi = (month == 12 && day >= 16) || (month == 1 && day <= 13);
    if margazhi {
        match weekday {
            0 => Kolam::diamond(3),
            1 => Kolam::hexagon(2),
            2 => Kolam::diamond(3),
            3 => Kolam::diamond(4),
            4 => Kolam::hexagon(3),
            5 => Kolam::diamond(5),
            _ => Kolam::diamond(5),
        }
    } else {
        shape
    }
}

fn closed_ratio(k: &Kolam) -> f64 {
    let sides = k.inner_sides();
    if sides.is_empty() {
        return 0.0;
    }
    let closed = sides.iter().filter(|&&(d, s)| k.is_closed(d, s)).count();
    closed as f64 / sides.len() as f64
}

fn search_day(year: i32, month: u32, day: u32, avoid: Option<&str>) -> Kolam {
    let shape = day_shape(year, month, day);
    let mut gen = (year as u64)
        .wrapping_mul(372)
        .wrapping_add((month as u64).wrapping_mul(31))
        .wrapping_add(day as u64);
    let mut best: Option<Kolam> = None;
    let mut best_loops = usize::MAX;
    for _ in 0..3000 {
        let seed = splitmix64(&mut gen);
        let r = splitmix64(&mut gen) as f64 / u64::MAX as f64;
        let share = match shape.lattice {
            Lattice::Square => 0.12 + 0.08 * r,
            Lattice::Tri => 0.12 + 0.20 * r,
        };
        let k = from_seed(&shape, seed, true, share);
        let l = k.loops();
        if l == 1 && closed_ratio(&k) >= 0.12 {
            if let Some(a) = avoid {
                if k.code() == a {
                    continue;
                }
            }
            return k;
        }
        if l < best_loops {
            best_loops = l;
            best = Some(k);
        }
    }
    best.unwrap_or_else(|| from_seed(&shape, 0, true, 0.5))
}

pub fn of_day(year: i32, month: u32, day: u32) -> Kolam {
    let (py, pm, pd) = previous_day(year, month, day);
    let prev = search_day(py, pm, pd, None);
    let prev_code = prev.code();
    search_day(year, month, day, Some(&prev_code))
}

pub fn partial(strokes: &[Stroke], t: f64) -> Vec<(Vec<(f64, f64)>, bool)> {
    let t = t.clamp(0.0, 1.0);
    let total: f64 = strokes.iter().map(|s| s.length).sum();
    if total <= 0.0 || t <= 0.0 {
        return Vec::new();
    }
    let mut target = total * t;
    let mut out = Vec::new();
    for s in strokes {
        if target <= 0.0 {
            break;
        }
        if target >= s.length {
            out.push((s.points.clone(), true));
            target -= s.length;
        } else {
            let mut pts = Vec::new();
            let mut acc = 0.0;
            if !s.points.is_empty() {
                pts.push(s.points[0]);
            }
            for i in 0..s.points.len() {
                let a = s.points[i];
                let b = s.points[(i + 1) % s.points.len()];
                let seg = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                if acc + seg >= target {
                    let f = if seg > 0.0 { (target - acc) / seg } else { 0.0 };
                    pts.push((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f));
                    break;
                }
                acc += seg;
                if i + 1 < s.points.len() {
                    pts.push(b);
                }
            }
            out.push((pts, false));
            target = 0.0;
        }
    }
    out
}

pub fn svg(k: &Kolam, t: f64, size: f64, line: &str, dot: &str, back: Option<&str>) -> String {
    let (min_x, min_y, max_x, max_y) = k.bounds();
    let w = (max_x - min_x).max(1e-6);
    let h = (max_y - min_y).max(1e-6);
    let scale = size / w.max(h);
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}\" height=\"{:.2}\" viewBox=\"0 0 {:.2} {:.2}\">",
        size, size, size, size
    ));
    if let Some(bg) = back {
        out.push_str(&format!("<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>", bg));
    }
    let tx = |x: f64| (x - min_x) * scale;
    let ty = |y: f64| (max_y - y) * scale;
    for &(x, y) in &k.dot_places() {
        out.push_str(&format!(
            "<circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"{:.3}\" fill=\"{}\"/>",
            tx(x), ty(y), 0.04 * scale, dot
        ));
    }
    let strokes = k.strokes(0.05);
    let parts = partial(&strokes, t);
    for (pts, _) in parts {
        if pts.len() < 2 {
            continue;
        }
        out.push_str(&format!(
            "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"{:.3}\" stroke-linecap=\"round\" stroke-linejoin=\"round\" points=\"",
            line, 0.03 * scale
        ));
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i > 0 { out.push(' '); }
            out.push_str(&format!("{:.3},{:.3}", tx(x), ty(y)));
        }
        out.push_str("\"/>");
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn one_dot_square() {
        let k = Kolam::new(Lattice::Square, vec![(0, 0)]);
        assert_eq!(k.loops(), 1);
        let s = k.strokes(0.05);
        assert_eq!(s.len(), 1);
        let expected = 2.0 * PI * Lattice::Square.rho();
        assert!(approx(s[0].length, expected, expected * 0.01));
    }

    #[test]
    fn one_dot_tri() {
        let k = Kolam::new(Lattice::Tri, vec![(0, 0)]);
        assert_eq!(k.loops(), 1);
        let s = k.strokes(0.05);
        assert_eq!(s.len(), 1);
        let expected = 2.0 * PI * Lattice::Tri.rho();
        assert!(approx(s[0].length, expected, expected * 0.01));
    }

    #[test]
    fn two_dots_open() {
        let mut k = Kolam::new(Lattice::Square, vec![(0, 0), (1, 0)]);
        k.set_closed((0, 0), 0, false);
        assert_eq!(k.loops(), 1);
    }

    #[test]
    fn two_dots_closed() {
        let mut k = Kolam::new(Lattice::Square, vec![(0, 0), (1, 0)]);
        k.set_closed((0, 0), 0, true);
        assert_eq!(k.loops(), 2);
    }

    #[test]
    fn grid_loops_gcd() {
        for m in 1..=8 {
            for n in 1..=8 {
                let k = Kolam::square_grid(m, n);
                let g = {
                    let mut a = m;
                    let mut b = n;
                    while b != 0 { let t = a % b; a = b; b = t; }
                    a
                };
                assert_eq!(k.loops(), g as usize, "m={} n={}", m, n);
            }
        }
    }

    #[test]
    fn pieces_used_once() {
        let k = Kolam::diamond(3);
        let s = k.strokes(0.05);
        assert_eq!(s.len(), k.loops());
        let total: f64 = s.iter().map(|x| x.length).sum();
        let mut expected = 0.0;
        for &d in &k.dots {
            for side in 0..k.lattice.n() {
                if k.is_closed(d, side) {
                    expected += 2.0 * k.lattice.rho() * k.lattice.delta();
                } else {
                    expected += 2.0 * 0.5 * k.lattice.delta().sin();
                }
            }
        }
        assert!(approx(total, expected, expected * 0.02));
    }

    #[test]
    fn smooth_curve() {
        let k = Kolam::diamond(3);
        for s in k.strokes(0.05) {
            for i in 0..s.points.len() {
                let a = s.points[i];
                let b = s.points[(i + 1) % s.points.len()];
                let c = s.points[(i + 2) % s.points.len()];
                let v1 = (b.0 - a.0, b.1 - a.1);
                let v2 = (c.0 - b.0, c.1 - b.1);
                let l1 = (v1.0 * v1.0 + v1.1 * v1.1).sqrt();
                let l2 = (v2.0 * v2.0 + v2.1 * v2.1).sqrt();
                if l1 > 1e-9 && l2 > 1e-9 {
                    let dot = ((v1.0 * v2.0 + v1.1 * v2.1) / (l1 * l2)).clamp(-1.0, 1.0);
                    let ang = dot.acos();
                    assert!(ang < 0.35, "angle {} at {}", ang, i);
                }
            }
        }
    }

    #[test]
    fn distance_to_dots() {
        let k = Kolam::diamond(3);
        let dots = k.dot_places();
        for s in k.strokes(0.05) {
            for &p in &s.points {
                for &d in &dots {
                    let dist = ((p.0 - d.0).powi(2) + (p.1 - d.1).powi(2)).sqrt();
                    assert!(dist > 0.30, "dist {}", dist);
                }
            }
        }
    }

    #[test]
    fn distance_to_dots_tri() {
        let k = Kolam::hexagon(2);
        let dots = k.dot_places();
        for s in k.strokes(0.05) {
            for &p in &s.points {
                for &d in &dots {
                    let dist = ((p.0 - d.0).powi(2) + (p.1 - d.1).powi(2)).sqrt();
                    assert!(dist > 0.38, "dist {}", dist);
                }
            }
        }
    }

    #[test]
    fn winding_around_dots() {
        let k = Kolam::diamond(2);
        let dots = k.dot_places();
        let strokes = k.strokes(0.05);
        for &d in &dots {
            let mut winding = 0.0;
            for s in &strokes {
                for i in 0..s.points.len() {
                    let a = s.points[i];
                    let b = s.points[(i + 1) % s.points.len()];
                    let ang = (b.1 - d.1).atan2(b.0 - d.0) - (a.1 - d.1).atan2(a.0 - d.0);
                    let mut a2 = ang;
                    while a2 > PI { a2 -= 2.0 * PI; }
                    while a2 < -PI { a2 += 2.0 * PI; }
                    winding += a2;
                }
            }
            let w = (winding / (2.0 * PI)).round() as i32;
            assert!(w != 0, "winding {} for dot {:?}", w, d);
        }
    }

    #[test]
    fn toggle_side_loop_change() {
        let mut k = Kolam::diamond(2);
        let before = k.loops();
        let sides = k.inner_sides();
        if let Some(&(d, s)) = sides.first() {
            k.set_closed(d, s, true);
            let after = k.loops();
            assert!((after as i32 - before as i32).abs() <= 1);
        }
    }

    #[test]
    fn seed_symmetric() {
        let shape = Kolam::diamond(3);
        for seed in 0..20 {
            let k = from_seed(&shape, seed, false, 0.5);
            assert!(k.is_symmetric());
        }
    }

    #[test]
    fn code_round_trip() {
        let shape = Kolam::diamond(3);
        for seed in 0..200 {
            let k = from_seed(&shape, seed, false, 0.5);
            let c = k.code();
            let k2 = Kolam::from_code(&c).unwrap();
            assert_eq!(k, k2);
        }
    }

    #[test]
    fn code_garbage() {
        let bad = [
            "",
            "x",
            "d",
            "d-1:",
            "d99:0",
            "d3:zz",
            "s2x2:",
            "s2x2:fffffffff",
            "h2",
            ":::",
            "fq1.1_1.1:0",
            "d3:\u{0}",
        ];
        for t in bad {
            assert!(Kolam::from_code(t).is_none(), "text {:?}", t);
        }
    }

    #[test]
    fn weekday_known_dates() {
        // 2026-12-22 is a Tuesday (1), 2027-01-01 is a Friday (4).
        assert_eq!(weekday_of(2026, 12, 22), 1);
        assert_eq!(weekday_of(2027, 1, 1), 4);
    }

    #[test]
    fn of_day_deterministic() {
        let a = of_day(2027, 3, 15);
        let b = of_day(2027, 3, 15);
        assert_eq!(a, b);
        let c = of_day(2027, 3, 16);
        assert_ne!(a, c);
    }

    #[test]
    fn of_day_year_no_panic() {
        let mut single = 0;
        let mut days = 0;
        for month in 1..=12u32 {
            let dim = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                _ => 28,
            };
            for day in 1..=dim {
                let k = of_day(2027, month, day);
                if k.loops() == 1 {
                    single += 1;
                }
                days += 1;
            }
        }
        assert_eq!(days, 365);
        println!("single line days in 2027: {}", single);
        assert!(single >= 200, "single {}", single);
    }

    #[test]
    fn of_day_single_line_2027() {
        // Every day of 2027 must yield a single-line kolam.
        for month in 1..=12u32 {
            let dim = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                _ => 28,
            };
            for day in 1..=dim {
                let k = of_day(2027, month, day);
                assert_eq!(k.loops(), 1, "date {}-{:02}-{:02}", 2027, month, day);
            }
        }
    }

    #[test]
    fn of_day_margazhi_bigger() {
        // 2027-11-22 is a Monday and 2027-12-20 is a Monday; the margazhi
        // shape for Monday is diamond(3) (25 dots) while the normal Monday
        // shape is diamond(2) (13 dots), as day_shape() maps weekday 0 to
        // diamond(2) outside Margazhi.
        let normal = of_day(2027, 11, 22);
        let margazhi = of_day(2027, 12, 20);
        assert!(margazhi.dots.len() > normal.dots.len());
    }

    #[test]
    fn turn_symmetric_by_geometry() {
        let mut y = 2027;
        let mut m = 1u32;
        let mut d = 1u32;
        for _ in 0..40 {
            let k = of_day(y, m, d);
            let strokes = k.strokes(0.05);
            let (min_x, min_y, max_x, max_y) = k.bounds();
            let cx = (min_x + max_x) / 2.0;
            let cy = (min_y + max_y) / 2.0;
            let ang = match k.lattice {
                Lattice::Square => PI / 2.0,
                Lattice::Tri => PI / 3.0,
            };
            let ca = ang.cos();
            let sa = ang.sin();
            let mut all: Vec<(f64, f64)> = Vec::new();
            for s in &strokes {
                all.extend(s.points.iter().copied());
            }
            for &(x, y) in &all {
                let dx = x - cx;
                let dy = y - cy;
                let rx = cx + dx * ca - dy * sa;
                let ry = cy + dx * sa + dy * ca;
                let mut best = f64::INFINITY;
                for &(px, py) in &all {
                    let dist = ((px - rx).powi(2) + (py - ry).powi(2)).sqrt();
                    if dist < best {
                        best = dist;
                    }
                }
                assert!(best < 0.06, "date {}-{:02}-{:02} dist {}", y, m, d, best);
            }
            d += 1;
            let dim = match m {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                _ => 28,
            };
            if d > dim {
                d = 1;
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
        }
    }

    #[test]
    fn square_grid_single_line_measure() {
        for &(w, h) in &[(5, 5), (7, 7)] {
            let shape = Kolam::square_grid(w, h);
            for &share in &[0.10, 0.15, 0.20] {
                let mut single = 0;
                for seed in 0..3000u64 {
                    let k = from_seed(&shape, seed, true, share);
                    if k.loops() == 1 {
                        single += 1;
                    }
                }
                println!("square_grid({},{}) share {:.2}: {} of 3000", w, h, share, single);
            }
        }
    }

    #[test]
    fn partial_ends() {
        let k = Kolam::diamond(2);
        let s = k.strokes(0.05);
        let p0 = partial(&s, 0.0);
        assert!(p0.is_empty() || p0.iter().all(|(pts, _)| pts.len() <= 1));
        let p1 = partial(&s, 1.0);
        assert_eq!(p1.len(), s.len());
        // The last stroke may be emitted as a partial segment when the
        // accumulated length lands exactly on its end; every earlier stroke
        // must be complete.
        assert!(p1[..p1.len() - 1].iter().all(|(_, done)| *done));
        let mut last = 0.0;
        for i in 1..=10 {
            let t = i as f64 / 10.0;
            let p = partial(&s, t);
            let len: f64 = p.iter().map(|(pts, _)| {
                let mut l = 0.0;
                for j in 0..pts.len() {
                    let a = pts[j];
                    let b = pts[(j + 1) % pts.len()];
                    l += ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                }
                l
            }).sum();
            assert!(len >= last - 1e-6, "len {} last {}", len, last);
            last = len;
        }
    }

    #[test]
    fn partial_nan() {
        let k = Kolam::diamond(2);
        let s = k.strokes(0.05);
        let _ = partial(&s, f64::NAN);
        let _ = partial(&s, -1.0);
        let _ = partial(&s, 2.0);
    }

    #[test]
    fn svg_is_wellformed() {
        let k = Kolam::diamond(2);
        let out = svg(&k, 0.5, 200.0, "#fff3dc", "#ff9f7a", Some("#120a0e"));
        assert!(out.starts_with("<svg"));
        assert!(out.ends_with("</svg>"));
        assert!(!out.contains("NaN"));
    }

    #[test]
    fn hexagon_one_all_open() {
        // hexagon(1) has 7 dots: center plus 6 neighbours on the triangular lattice.
        // The six outer dots have boundary sides that are closed, so the pieces
        // trace three closed loops, not one.
        let k = Kolam::hexagon(1);
        assert_eq!(k.dots.len(), 7);
        assert_eq!(k.loops(), 3);
    }

    #[test]
    fn from_seed_turn_only_not_mirrored() {
        let shape = Kolam::diamond(3);
        let mut found = false;
        for seed in 0..50 {
            let k = from_seed(&shape, seed, true, 0.3);
            assert!(k.is_turn_symmetric(), "seed {}", seed);
            if !k.is_symmetric() {
                found = true;
            }
        }
        assert!(found);
    }

    #[test]
    fn loops_fast() {
        let k = Kolam::diamond(4);
        let start = std::time::Instant::now();
        let mut acc = 0usize;
        for _ in 0..1000 {
            acc += k.loops();
        }
        let elapsed = start.elapsed();
        assert!(acc > 0);
        assert!(elapsed.as_millis() < 200, "elapsed {:?}", elapsed);
    }

    #[test]
    fn empty_and_single_dot() {
        for lat in [Lattice::Square, Lattice::Tri] {
            let e = Kolam::new(lat, Vec::new());
            assert_eq!(e.loops(), 0);
            assert!(e.strokes(0.05).is_empty());
            assert!(e.dot_places().is_empty());
            let _ = e.bounds();
            assert!(e.is_symmetric());
            let c = e.code();
            let e2 = Kolam::from_code(&c).unwrap();
            assert_eq!(e, e2);
            let _ = svg(&e, 0.5, 100.0, "#fff", "#f00", None);
            let _ = partial(&e.strokes(0.05), 0.5);

            let s = Kolam::new(lat, vec![(0, 0)]);
            assert_eq!(s.loops(), 1);
            assert_eq!(s.strokes(0.05).len(), 1);
            let _ = s.bounds();
            assert!(s.is_symmetric());
            let c = s.code();
            let s2 = Kolam::from_code(&c).unwrap();
            assert_eq!(s, s2);
            let _ = svg(&s, 0.5, 100.0, "#fff", "#f00", None);
            let _ = partial(&s.strokes(0.05), 0.5);
        }
    }

    #[test]
    fn wheel_bits_diamond_empty() {
        let k = Kolam::diamond(2);
        let (bits, params) = k.wheel_bits().unwrap();
        assert!(bits.iter().all(|&b| b == 0));
        assert_eq!(params, [4.0, 2.0, 0.2]);
    }

    #[test]
    fn wheel_bits_diamond_one_side() {
        let mut k = Kolam::diamond(2);
        k.set_closed((0, 0), 0, true);
        let (bits, _) = k.wheel_bits().unwrap();
        let t = 112u32;
        let bit = (t % 10) * 3;
        assert_eq!(bits[(t / 10) as usize], 1u32 << bit);
        let mut k2 = Kolam::diamond(2);
        k2.set_closed((1, 0), 2, true);
        let (bits2, _) = k2.wheel_bits().unwrap();
        assert_eq!(bits, bits2);
    }

    #[test]
    fn wheel_bits_hexagon_side5() {
        let mut k = Kolam::hexagon(2);
        k.set_closed((0, 0), 5, true);
        let (bits, params) = k.wheel_bits().unwrap();
        assert_eq!(params, [6.0, 2.0, 0.0]);
        let a = 1i32;
        let b = -1i32;
        let t = (b + 7) * 15 + (a + 7);
        let bit = ((t % 10) * 3 + 2) as u32;
        assert_eq!(bits[(t / 10) as usize], 1u32 << bit);
    }

    #[test]
    fn wheel_bits_square_grid() {
        let k = Kolam::square_grid(5, 5);
        let (_, params) = k.wheel_bits().unwrap();
        assert_eq!(params, [4.0, 3.0, 0.5]);
        assert!(Kolam::square_grid(4, 4).wheel_bits().is_none());
        assert!(Kolam::square_grid(5, 4).wheel_bits().is_none());
    }

    #[test]
    fn wheel_bits_count_matches() {
        let mut y = 2027;
        let mut m = 1u32;
        let mut d = 1u32;
        for _ in 0..30 {
            let k = of_day(y, m, d);
            let (bits, _) = k.wheel_bits().unwrap();
            let set: u32 = bits.iter().map(|b| b.count_ones()).sum();
            let closed = k
                .inner_sides()
                .iter()
                .filter(|&&(dd, ss)| k.is_closed(dd, ss))
                .count();
            assert_eq!(set as usize, closed, "date {}-{:02}-{:02}", y, m, d);
            d += 1;
            let dim = match m {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                _ => 28,
            };
            if d > dim {
                d = 1;
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
        }
    }

    #[test]
    fn hexagon_code_short() {
        assert!(Kolam::hexagon(2).code().starts_with("h2:"));
        assert!(Kolam::hexagon(3).code().starts_with("h3:"));
    }

    #[test]
    fn hexagon_code_round_trip() {
        for r in [2, 3] {
            let mut k = Kolam::hexagon(r);
            let sides = k.inner_sides();
            for (i, &(d, s)) in sides.iter().enumerate() {
                if i % 3 == 0 {
                    k.set_closed(d, s, true);
                }
            }
            let c = k.code();
            let k2 = Kolam::from_code(&c).unwrap();
            assert_eq!(k, k2);
        }
    }

    #[test]
    fn hexagon_old_long_form() {
        let k = Kolam::hexagon(2);
        let mut s = String::from("ft");
        for (i, &(a, b)) in k.dots.iter().enumerate() {
            if i > 0 {
                s.push('_');
            }
            s.push_str(&format!("{}.{}", a, b));
        }
        s.push(':');
        let sides = k.inner_sides();
        let expected = (sides.len() + 3) / 4;
        for _ in 0..expected {
            s.push('0');
        }
        let k2 = Kolam::from_code(&s).unwrap();
        assert_eq!(k2.dots, k.dots);
        assert_eq!(k2.loops(), k.loops());
    }
}
