//! The closed area around a point, for a HATCH made by picking points (Gambas' `HatchBoundary`).
//!
//! The entities that can be a boundary (lines, polylines, arcs, circles, ellipses, splines) become segments, cut
//! where they cross, and make a plane graph: the nodes are the ends and the crossings, the edges the pieces between
//! them. Loose branches (that close nothing) are pruned. A ray from the point towards +X finds the nearest edge,
//! and the face on its left is walked: if it turns counterclockwise it is the boundary around the point; if
//! clockwise, it is the outside of a group lying inside that face (an island) and the ray goes on to the next edge
//! of another group. The islands are the other groups inside the boundary: each gives its outside, and the HATCH's
//! odd-even fill leaves them empty.
//!
//! The same graph gives the boundaries of selected entities (`outer_loops`): each connected group's outside.

use std::collections::{HashMap, HashSet};

use glam::DVec2;

use crate::curves;
use crate::geometry;
use crate::{Entity, EntityKind};

/// Points a full circle is drawn with, as a boundary.
const CIRCLE_SEGMENTS: f64 = 96.0;

/// Whether an entity can be part of a boundary.
pub fn can_bound(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Line(_) | EntityKind::LwPolyline(_) | EntityKind::Arc(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_) | EntityKind::Spline(_))
}

/// An entity as a polyline (`cadHatch.BorderToXY`), undashed; empty if it can't be a boundary.
pub fn outline(e: &Entity) -> Vec<DVec2> {
    match &e.kind {
        EntityKind::Line(l) => vec![l.start.truncate(), l.end.truncate()],
        EntityKind::LwPolyline(p) => geometry::bulged(&p.vertices, p.closed),
        EntityKind::Spline(s) => geometry::spline_points(s),
        EntityKind::Arc(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_) => {
            let r = curves::range(&e.kind);
            let n = ((r.length() / std::f64::consts::TAU * CIRCLE_SEGMENTS).ceil() as usize).max(4);
            (0..=n).map(|i| curves::point_at(&e.kind, r.start + r.length() * i as f64 / n as f64)).collect()
        }
        _ => vec![],
    }
}

/// The boundaries of the area around `p`: the first is the outside, the others the islands; each closed (the
/// last point repeats the first). Empty if `p` isn't enclosed.
pub fn loops_at(entities: &[&Entity], p: DVec2) -> Vec<Vec<DVec2>> {
    let Some(mut g) = Graph::new(entities) else { return vec![] };
    let Some((outer, comp)) = g.face_around(p) else { return vec![] };
    let mut out = vec![outer];
    let mut done = HashSet::from([comp]);
    for n in 0..g.adj.len() {
        let c = g.comp[n];
        if g.adj[n].is_empty() || !done.insert(c) {
            continue;
        }
        if !inside(&out[0], g.nodes[n]) {
            continue;
        }
        if let Some(island) = g.outer_face(c) {
            out.push(island);
        }
    }
    out
}

/// Each connected group's outside, closed (boundaries chosen by selecting their entities).
pub fn outer_loops(entities: &[&Entity]) -> Vec<Vec<DVec2>> {
    let Some(mut g) = Graph::new(entities) else { return vec![] };
    let comps: Vec<usize> = {
        let mut seen = HashSet::new();
        (0..g.adj.len()).filter(|&n| !g.adj[n].is_empty()).map(|n| g.comp[n]).filter(|c| seen.insert(*c)).collect()
    };
    comps.into_iter().filter_map(|c| g.outer_face(c)).collect()
}

/// Whether `p` is inside the closed polygon (odd crossings).
pub fn inside(poly: &[DVec2], p: DVec2) -> bool {
    let mut odd = false;
    for w in poly.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

/// Area of a closed polygon, positive if it turns counterclockwise.
pub fn signed_area(poly: &[DVec2]) -> f64 {
    poly.windows(2).map(|w| w[0].perp_dot(w[1])).sum::<f64>() / 2.0
}

struct Graph {
    nodes: Vec<DVec2>,
    /// Each node's neighbours, counterclockwise from +X
    adj: Vec<Vec<usize>>,
    /// Edge node → neighbour already walked
    used: HashSet<(usize, usize)>,
    /// Each node's connected group
    comp: Vec<usize>,
}

impl Graph {
    fn new(entities: &[&Entity]) -> Option<Graph> {
        // segments
        let mut segs: Vec<(DVec2, DVec2)> = Vec::new();
        for e in entities {
            for w in outline(e).windows(2) {
                if w[0] != w[1] {
                    segs.push((w[0], w[1]));
                }
            }
        }
        if segs.len() < 2 {
            return None;
        }
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for (a, b) in &segs {
            lo = lo.min(a.min(*b));
            hi = hi.max(a.max(*b));
        }
        // tolerance relative to the size of what there is
        let tol = ((hi - lo).max_element() * 1e-9).max(1e-12);
        let params = split(&segs, tol);

        // nodes (points within the tolerance are one) and edges
        let mut g = Graph { nodes: Vec::new(), adj: Vec::new(), used: HashSet::new(), comp: Vec::new() };
        let cell = tol * 100.0;
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        let mut edges = HashSet::new();
        for (k, (a, b)) in segs.iter().enumerate() {
            let mut ts = params[k].clone();
            ts.sort_by(f64::total_cmp);
            let mut prev: Option<usize> = None;
            for t in ts {
                let n = g.node_at(*a + (*b - *a) * t, tol, cell, &mut grid);
                if let Some(p) = prev.filter(|p| *p != n) {
                    if edges.insert((p.min(n), p.max(n))) {
                        g.adj[p].push(n);
                        g.adj[n].push(p);
                    }
                }
                prev = Some(n);
            }
        }
        g.prune();
        g.sort_by_angle();
        g.components();
        Some(g)
    }

    fn node_at(&mut self, p: DVec2, tol: f64, cell: f64, grid: &mut HashMap<(i64, i64), Vec<usize>>) -> usize {
        let (cx, cy) = ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        for ix in cx - 1..=cx + 1 {
            for iy in cy - 1..=cy + 1 {
                for &n in grid.get(&(ix, iy)).into_iter().flatten() {
                    let d = (self.nodes[n] - p).abs();
                    if d.x <= tol * 10.0 && d.y <= tol * 10.0 {
                        return n;
                    }
                }
            }
        }
        self.nodes.push(p);
        self.adj.push(Vec::new());
        grid.entry((cx, cy)).or_default().push(self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    /// Loose branches go: a node with one neighbour can't be on a closed boundary.
    fn prune(&mut self) {
        let mut stack: Vec<usize> = (0..self.adj.len()).filter(|&n| self.adj[n].len() == 1).collect();
        while let Some(n) = stack.pop() {
            if self.adj[n].len() != 1 {
                continue;
            }
            let next = self.adj[n][0];
            self.adj[n].clear();
            self.adj[next].retain(|&x| x != n);
            if self.adj[next].len() == 1 {
                stack.push(next);
            }
        }
    }

    fn sort_by_angle(&mut self) {
        for n in 0..self.adj.len() {
            let at = self.nodes[n];
            let nodes = &self.nodes;
            self.adj[n].sort_by(|a, b| {
                let (da, db) = (nodes[*a] - at, nodes[*b] - at);
                da.y.atan2(da.x).total_cmp(&db.y.atan2(db.x))
            });
        }
    }

    fn components(&mut self) {
        self.comp = vec![usize::MAX; self.adj.len()];
        let mut c = 0;
        for n in 0..self.adj.len() {
            if self.comp[n] != usize::MAX || self.adj[n].is_empty() {
                continue;
            }
            self.comp[n] = c;
            let mut stack = vec![n];
            while let Some(x) = stack.pop() {
                for &y in &self.adj[x] {
                    if self.comp[y] == usize::MAX {
                        self.comp[y] = c;
                        stack.push(y);
                    }
                }
            }
            c += 1;
        }
    }

    /// The face around `p` (counterclockwise) and its group.
    fn face_around(&mut self, p: DVec2) -> Option<(Vec<DVec2>, usize)> {
        // the edges the ray y = p.y, x > p.x crosses, each turned so that p is on its left
        let mut hits: Vec<(f64, usize, usize)> = Vec::new();
        for a in 0..self.adj.len() {
            for &b in &self.adj[a] {
                let (na, nb) = (self.nodes[a], self.nodes[b]);
                if b < a || (na.y > p.y) == (nb.y > p.y) {
                    continue;
                }
                let x = na.x + (p.y - na.y) * (nb.x - na.x) / (nb.y - na.y);
                if x <= p.x {
                    continue;
                }
                hits.push(if nb.y > na.y { (x, a, b) } else { (x, b, a) });
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        // nearest first, past the groups that turned out to be islands
        let mut skip = HashSet::new();
        for (_, a, b) in hits {
            let c = self.comp[a];
            if skip.contains(&c) {
                continue;
            }
            if let Some(face) = self.trace(a, b, false) {
                if signed_area(&face) > 0.0 {
                    return Some((face, c));
                }
            }
            skip.insert(c);
        }
        None
    }

    /// A group's outside: its one clockwise face, closed.
    fn outer_face(&mut self, comp: usize) -> Option<Vec<DVec2>> {
        for n in 0..self.adj.len() {
            if self.comp[n] != comp {
                continue;
            }
            for i in 0..self.adj[n].len() {
                let m = self.adj[n][i];
                if self.used.contains(&(n, m)) {
                    continue;
                }
                if let Some(face) = self.trace(n, m, true) {
                    if signed_area(&face) < 0.0 {
                        return Some(face);
                    }
                }
            }
        }
        None
    }

    /// Walks the face on the left of the edge a → b; closed. `mark`: the edges walked aren't walked again.
    fn trace(&mut self, a: usize, b: usize, mark: bool) -> Option<Vec<DVec2>> {
        let mut face = vec![self.nodes[a]];
        let (mut u, mut v) = (a, b);
        for _ in 0..=self.nodes.len() * 2 {
            if mark {
                self.used.insert((u, v));
            }
            face.push(self.nodes[v]);
            // at v, the edge just clockwise from the one coming back from u
            let k = self.adj[v].iter().position(|&x| x == u)?;
            let w = self.adj[v][if k == 0 { self.adj[v].len() - 1 } else { k - 1 }];
            (u, v) = (v, w);
            if u == a && v == b {
                return Some(face);
            }
        }
        None
    }
}

/// Where each segment is cut (parameters 0 to 1, with its ends) by the others, and by the ends of those lying on
/// it. A sweep in X compares only the segments that overlap in X.
fn split(segs: &[(DVec2, DVec2)], tol: f64) -> Vec<Vec<f64>> {
    let mut params: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segs.len()];
    let min_x: Vec<f64> = segs.iter().map(|(a, b)| a.x.min(b.x)).collect();
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by(|a, b| min_x[*a].total_cmp(&min_x[*b]));
    for i in 0..order.len() {
        let k = order[i];
        let (a0, a1) = segs[k];
        let la = a0.distance(a1);
        for &j in &order[i + 1..] {
            if min_x[j] > a0.x.max(a1.x) + tol {
                break;
            }
            let (b0, b1) = segs[j];
            if b0.y.min(b1.y) > a0.y.max(a1.y) + tol || b0.y.max(b1.y) < a0.y.min(a1.y) - tol {
                continue;
            }
            let lb = b0.distance(b1);
            let d = (a1 - a0).perp_dot(b1 - b0);
            if d.abs() > 1e-12 * la * lb {
                let t = (b0 - a0).perp_dot(b1 - b0) / d;
                let u = (b0 - a0).perp_dot(a1 - a0) / d;
                if t >= -tol / la && t <= 1.0 + tol / la && u >= -tol / lb && u <= 1.0 + tol / lb {
                    params[k].push(t.clamp(0.0, 1.0));
                    params[j].push(u.clamp(0.0, 1.0));
                }
            } else if (b0 - a0).perp_dot(a1 - a0).abs() <= tol * la {
                // parallel on the same line: each is cut at the other's ends
                let mut on = |k: usize, p: DVec2, (s0, s1): (DVec2, DVec2), len: f64| {
                    let t = (p - s0).dot(s1 - s0) / (len * len);
                    if t > 0.0 && t < 1.0 {
                        params[k].push(t);
                    }
                };
                on(k, b0, segs[k], la);
                on(k, b1, segs[k], la);
                on(j, a0, segs[j], lb);
                on(j, a1, segs[j], lb);
            }
        }
    }
    params
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Circle, Line};
    use crate::{Drawing, Handle};
    use glam::DVec3;

    fn ent(kind: EntityKind) -> Entity {
        let mut drw = Drawing::blank();
        Entity {
            handle: Handle(drw.new_handle().0),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> Entity {
        ent(EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) }))
    }

    #[test]
    fn a_square_of_lines_that_overshoot_with_a_circle_inside() {
        // a 10 x 10 square whose sides go past the corners, a loose line, and a circle in it
        let es = [
            line((-2.0, 0.0), (12.0, 0.0)),
            line((10.0, -2.0), (10.0, 12.0)),
            line((12.0, 10.0), (-2.0, 10.0)),
            line((0.0, 12.0), (0.0, -2.0)),
            line((20.0, 20.0), (30.0, 30.0)),
            ent(EntityKind::Circle(Circle { center: DVec3::new(5.0, 5.0, 0.0), radius: 2.0 })),
        ];
        let refs: Vec<&Entity> = es.iter().collect();
        let loops = loops_at(&refs, DVec2::new(1.0, 1.0));
        assert_eq!(loops.len(), 2, "the square and the circle as an island");
        assert!((signed_area(&loops[0]) - 100.0).abs() < 1e-9);
        assert!(signed_area(&loops[1]) < 0.0 && (signed_area(&loops[1]).abs() - std::f64::consts::PI * 4.0).abs() < 0.05);
        // inside the circle: only the circle
        let loops = loops_at(&refs, DVec2::new(5.0, 5.0));
        assert_eq!(loops.len(), 1);
        assert!(signed_area(&loops[0]) > 12.0);
        // outside everything: nothing
        assert!(loops_at(&refs, DVec2::new(50.0, 5.0)).is_empty());
        // selected: each group's outside
        assert_eq!(outer_loops(&refs).len(), 2);
    }
}
