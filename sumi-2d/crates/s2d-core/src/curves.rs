//! The geometry of the curves for the tools that cut, break and copy in parallel (Trim, Break, Divide, Offset), as
//! Gambas' `Curves` module.
//!
//! Edges: what cuts is seen as a list of pieces (`Piece`): straight segments and counterclockwise arcs. Ellipses
//! and splines go as many straight segments.
//!
//! Each curve that is cut has a parameter that grows along it (`range`):
//! - LINE: 0 to 1
//! - ARC: radians from its start angle, 0 to its sweep
//! - CIRCLE: radians from the X axis, 0 to 2π, closed
//! - ELLIPSE: the parametric angle from the start, 0 to the sweep; closed if it is whole
//! - LWPOLYLINE: the segment's number plus the fraction inside it, 0 to the segments; closed if it is
//! - SPLINE: the knots' parameter, from knot p to knot n
//!
//! In the closed ones a part can go past the end: `part(e, a, b)` with b beyond the end goes on from the start.

use std::f64::consts::TAU;

use glam::{DVec2, DVec3};

use crate::entity::{Arc, Ellipse, LwPolyline, LwVertex, Spline};
use crate::{geometry, Drawing, Entity, EntityKind};

const EPS: f64 = 1e-9;
/// The segments ellipses and splines are looked at with
const CURVE_SAMPLES: usize = 360;
/// A bulge this small is straight (the same limit it is drawn with)
pub const MIN_BULGE: f64 = 0.001;

/// One piece of an edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
    Line(DVec2, DVec2),
    /// Counterclockwise from `start` (radians) for `sweep` (0 < sweep <= 2π)
    Arc { center: DVec2, radius: f64, start: f64, sweep: f64 },
}

/// Where a curve's parameter goes: from `start` to `end`; `closed` curves go round.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub start: f64,
    pub end: f64,
    pub closed: bool,
}

impl Range {
    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    /// How close two parameters must be to be the same
    pub fn tolerance(&self) -> f64 {
        EPS * self.length().abs().max(1.0)
    }
}

/// The curves these tools can cut, break and follow.
pub fn can_cut(k: &EntityKind) -> bool {
    matches!(k, EntityKind::Line(_) | EntityKind::Arc(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_) | EntityKind::LwPolyline(_) | EntityKind::Spline(_))
}

pub fn range(k: &EntityKind) -> Range {
    let open = |end: f64| Range { start: 0.0, end, closed: false };
    match k {
        EntityKind::Line(_) => open(1.0),
        EntityKind::Arc(a) => open(arc_data(a).sweep),
        EntityKind::Circle(_) => Range { start: 0.0, end: TAU, closed: true },
        EntityKind::Ellipse(e) => {
            let f = ellipse_data(e);
            if f.sweep >= TAU - EPS { Range { start: 0.0, end: TAU, closed: true } } else { open(f.sweep) }
        }
        EntityKind::LwPolyline(p) => {
            let p = Poly::of(p);
            Range { start: 0.0, end: p.segments() as f64, closed: p.closed }
        }
        EntityKind::Spline(sp) => {
            let n = sp.control_points.len();
            let p = sp.degree.max(1) as usize;
            let k = knots(sp);
            if n <= p || k.len() < n + 1 {
                return open(0.0);
            }
            Range { start: k[p], end: k[n], closed: false }
        }
        _ => open(0.0),
    }
}

/// The point of the curve at parameter `t`.
pub fn point_at(k: &EntityKind, t: f64) -> DVec2 {
    match k {
        EntityKind::Line(l) => l.start.truncate() + (l.end - l.start).truncate() * t,
        EntityKind::Arc(a) => {
            let f = arc_data(a);
            f.center + DVec2::from_angle(f.start + t) * f.radius
        }
        EntityKind::Circle(c) => c.center.truncate() + DVec2::from_angle(t) * c.radius,
        EntityKind::Ellipse(e) => ellipse_data(e).point(t),
        EntityKind::LwPolyline(p) => Poly::of(p).point_at(t),
        EntityKind::Spline(sp) => spline_point(sp, t),
        _ => DVec2::ZERO,
    }
}

/// The parameter of the curve's point nearest to `p`.
pub fn param_at(k: &EntityKind, p: DVec2) -> f64 {
    match k {
        EntityKind::Line(l) => {
            let (a, d) = (l.start.truncate(), (l.end - l.start).truncate());
            if d == DVec2::ZERO {
                return 0.0;
            }
            ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
        }
        EntityKind::Arc(a) => {
            let f = arc_data(a);
            clamp_angle(norm_2pi(ang(p - f.center) - f.start), f.sweep)
        }
        EntityKind::Circle(c) => norm_2pi(ang(p - c.center.truncate())),
        EntityKind::Ellipse(e) => {
            let f = ellipse_data(e);
            let d = p - f.center;
            // in the ellipse's axes, scaled to a circle of radius 1
            let a = norm_2pi(ang(DVec2::new(d.dot(f.u) / f.a, f.u.perp_dot(d) / f.b)) - f.start);
            if f.sweep >= TAU - EPS { a } else { clamp_angle(a, f.sweep) }
        }
        EntityKind::LwPolyline(pl) => Poly::of(pl).param_at(p),
        EntityKind::Spline(sp) => {
            // the nearest sample, then a search by thirds in the spans beside it
            let r = range(k);
            let n = CURVE_SAMPLES as f64;
            let dist = |t: f64| spline_point(sp, t).distance_squared(p);
            let mut best = (f64::MAX, r.start);
            for i in 0..=CURVE_SAMPLES {
                let t = r.start + r.length() * i as f64 / n;
                let d = dist(t);
                if d < best.0 {
                    best = (d, t);
                }
            }
            let (mut t0, mut t1) = ((best.1 - r.length() / n).max(r.start), (best.1 + r.length() / n).min(r.end));
            for _ in 0..50 {
                let (a, b) = (t0 + (t1 - t0) / 3.0, t1 - (t1 - t0) / 3.0);
                if dist(a) < dist(b) {
                    t1 = b;
                } else {
                    t0 = a;
                }
            }
            (t0 + t1) / 2.0
        }
        _ => 0.0,
    }
}

/// The part of the curve from parameter `a` to `b` (in closed ones b may go past the end and on from the start).
/// None if the part has no length.
pub fn part(k: &EntityKind, a: f64, b: f64) -> Option<EntityKind> {
    let r = range(k);
    if b - a <= r.tolerance() {
        return None;
    }
    Some(match k {
        EntityKind::Line(l) => {
            let mut l = l.clone();
            let (p, q) = (point_at(k, a), point_at(k, b));
            l.start = p.extend(l.start.z);
            l.end = q.extend(l.end.z);
            EntityKind::Line(l)
        }
        EntityKind::Arc(_) | EntityKind::Circle(_) => {
            let f = match k {
                EntityKind::Arc(x) => arc_data(x),
                EntityKind::Circle(c) => ArcData { center: c.center.truncate(), radius: c.radius, start: 0.0, sweep: TAU },
                _ => unreachable!(),
            };
            if b - a >= TAU - EPS {
                return Some(k.clone());
            }
            let z = match k {
                EntityKind::Arc(x) => x.center.z,
                EntityKind::Circle(c) => c.center.z,
                _ => 0.0,
            };
            EntityKind::Arc(Arc { center: f.center.extend(z), radius: f.radius, start_angle: norm_2pi(f.start + a), end_angle: norm_2pi(f.start + b) })
        }
        EntityKind::Ellipse(e) => {
            if b - a >= TAU - EPS {
                return Some(k.clone());
            }
            let f = ellipse_data(e);
            let mut e = e.clone();
            e.start_param = norm_2pi(f.start + a);
            e.end_param = norm_2pi(f.start + b);
            EntityKind::Ellipse(e)
        }
        EntityKind::LwPolyline(p) => EntityKind::LwPolyline(Poly::of(p).part(p, a, b)),
        EntityKind::Spline(sp) => EntityKind::Spline(spline_part(sp, a, b)),
        _ => return None,
    })
}

/// The parameters, sorted and without repeats, where the edges cut `target` (an edge doesn't cut itself: leave it out
/// of `edges`).
pub fn crossings(drw: &Drawing, target: &Entity, edges: &[&Entity]) -> Vec<f64> {
    let mine = pieces(drw, target);
    let bounds = pieces_bounds(&mine);
    let mut params = Vec::new();
    for edge in edges {
        if edge.handle == target.handle {
            continue;
        }
        let theirs = pieces(drw, edge);
        if !matches!(edge.kind, EntityKind::Ray(_)) && !overlap(bounds, pieces_bounds(&theirs)) {
            continue;
        }
        for p in &mine {
            for q in &theirs {
                for x in intersect(p, q) {
                    params.push(param_at(&target.kind, x));
                }
            }
        }
    }
    params.sort_by(f64::total_cmp);
    let tol = EPS * range(&target.kind).end.abs().max(1.0);
    params.dedup_by(|b, a| *b - *a <= tol);
    params
}

/// What remains of the curve when what lies between the cuts on each side of parameter `p` is trimmed: a list of
/// [a, b] (empty if the whole curve goes). None if there is nothing to trim (no cut, or only one in a closed curve).
pub fn trim_ranges(k: &EntityKind, cuts: &[f64], p: f64) -> Option<Vec<[f64; 2]>> {
    let r = range(k);
    let l = r.length();
    let tol = r.tolerance();
    if r.closed {
        // closed: two cuts are needed; the arc from the next cut to the one before remains, going round
        if cuts.len() < 2 {
            return None;
        }
        let (mut a, mut b) = (cuts[cuts.len() - 1] - l, cuts[0] + l);
        for &f in cuts {
            if f <= p && f > a {
                a = f;
            }
            if f > p && f < b {
                b = f;
            }
        }
        return Some(vec![[b, a + l]]);
    }
    let (mut a, mut b) = (r.start, r.end);
    let (mut cut_a, mut cut_b) = (false, false);
    for &f in cuts {
        if f > r.start + tol && f <= p && f > a {
            a = f;
            cut_a = true;
        }
        if f < r.end - tol && f > p && f < b {
            b = f;
            cut_b = true;
        }
    }
    // a cut right at an end works too: the part on that side goes whole
    if !cut_a && !cut_b {
        for &f in cuts {
            cut_a |= (f - r.start).abs() <= tol;
            cut_b |= (f - r.end).abs() <= tol;
        }
        if !cut_a && !cut_b {
            return None;
        }
    }
    let mut keep = Vec::new();
    if a > r.start + tol {
        keep.push([r.start, a]);
    }
    if b < r.end - tol {
        keep.push([b, r.end]);
    }
    Some(keep)
}

/// The parts that remain (`keep`, from `trim_ranges`): the first takes the entity's place, the rest are new
/// entities (with handles of their own, from `drw`). Empty when nothing has length.
pub fn apply_ranges(drw: &mut Drawing, e: &Entity, keep: &[[f64; 2]]) -> Vec<Entity> {
    let mut out = Vec::new();
    for r in keep {
        if let Some(kind) = part(&e.kind, r[0], r[1]) {
            let mut x = e.clone();
            if !out.is_empty() {
                x.handle = drw.new_handle();
            }
            x.kind = kind;
            out.push(x);
        }
    }
    out
}

/// A copy of the curve parallel to it at distance `d`, on the side of `p`. The error says why not.
pub fn offset(k: &EntityKind, d: f64, p: DVec2) -> Result<EntityKind, String> {
    if d <= 0.0 {
        return Err("The distance must be greater than zero".into());
    }
    Ok(match k {
        EntityKind::Line(l) => {
            let v = (l.end - l.start).truncate();
            let len = v.length();
            if len == 0.0 {
                return Err("The line has no length".into());
            }
            let mut side = v.perp_dot(p - l.start.truncate()).signum();
            if v.perp_dot(p - l.start.truncate()) == 0.0 {
                side = 1.0;
            }
            let shift = (v.perp() / len * d * side).extend(0.0);
            let mut l = l.clone();
            l.start += shift;
            l.end += shift;
            EntityKind::Line(l)
        }
        EntityKind::Circle(_) | EntityKind::Arc(_) => {
            let (c, r) = match k {
                EntityKind::Circle(c) => (c.center, c.radius),
                EntityKind::Arc(a) => (a.center, a.radius),
                _ => unreachable!(),
            };
            let r = if p.distance(c.truncate()) < r { r - d } else { r + d };
            if r <= 0.0 {
                return Err("The distance is larger than the radius".into());
            }
            let mut k = k.clone();
            match &mut k {
                EntityKind::Circle(c) => c.radius = r,
                EntityKind::Arc(a) => a.radius = r,
                _ => {}
            }
            k
        }
        EntityKind::Ellipse(e) => {
            // both half axes grow (or shrink) as much: it passes at the right distance through the four vertices
            let f = ellipse_data(e);
            let q = p - f.center;
            let (x, y) = (q.dot(f.u) / f.a, f.u.perp_dot(q) / f.b);
            let d = if x * x + y * y < 1.0 { -d } else { d };
            let (a, b) = (f.a + d, f.b + d);
            if b <= 0.0 {
                return Err("The distance is larger than the minor axis".into());
            }
            let mut e = e.clone();
            e.major_axis = (f.u * a).extend(e.major_axis.z);
            e.ratio = b / a;
            EntityKind::Ellipse(e)
        }
        EntityKind::LwPolyline(pl) => {
            let poly = Poly::of(pl);
            EntityKind::LwPolyline(poly.offset(pl, d * poly.side(p))?)
        }
        EntityKind::Spline(sp) => EntityKind::LwPolyline(offset_spline(k, sp, d, p)?),
        _ => return Err("Can't offset that entity".into()),
    })
}

/// A polyline's parts as loose lines and arcs (`PolylineParts.Explode`), with the segment each comes from;
/// segments of no length are left out.
pub fn polyline_parts(p: &LwPolyline) -> Vec<(usize, EntityKind)> {
    let poly = Poly::of(p);
    let z = p.elevation;
    let mut out = Vec::new();
    for i in 0..poly.segments() {
        let (a, b) = (poly.pts[i], poly.pts[i + 1]);
        if a == b {
            continue;
        }
        let kind = match poly.segment_arc(i) {
            Some(f) => EntityKind::Arc(Arc { center: f.center.extend(z), radius: f.radius, start_angle: f.start, end_angle: norm_2pi(f.start + f.sweep) }),
            None => EntityKind::Line(crate::entity::Line { start: a.extend(z), end: b.extend(z) }),
        };
        out.push((i, kind));
    }
    out
}

/// The polyline's segment nearest to `x` (`PolylineParts.SegmentAt`), and its ends when it is straight.
pub fn segment_at(p: &LwPolyline, x: DVec2) -> (usize, Option<(DVec2, DVec2)>) {
    let poly = Poly::of(p);
    let mut best = (f64::MAX, 0);
    for i in 0..poly.segments() {
        let d = poly.segment_point(i, poly.segment_param(i, x)).distance(x);
        if d < best.0 {
            best = (d, i);
        }
    }
    let i = best.1;
    let straight = (poly.segments() > 0 && poly.segment_arc(i).is_none()).then(|| (poly.pts[i], poly.pts[i + 1]));
    (i, straight)
}

/// The distance from `x` to a line's or an arc's points.
pub fn distance_to(k: &EntityKind, x: DVec2) -> f64 {
    point_at(k, param_at(k, x)).distance(x)
}

// ================================================ PIECES AND CROSSINGS ================================================

/// The exact pieces (segments and arcs) of an edge; empty if the entity doesn't cut.
pub fn pieces(drw: &Drawing, e: &Entity) -> Vec<Piece> {
    let mut out = Vec::new();
    match &e.kind {
        EntityKind::Line(l) => out.push(Piece::Line(l.start.truncate(), l.end.truncate())),
        EntityKind::Ray(r) => {
            let d = (r.through - r.base).truncate();
            if d.length() > 0.0 {
                out.push(Piece::Line(r.base.truncate(), r.base.truncate() + d.normalize() * 1e7));
            }
        }
        EntityKind::Circle(c) => out.push(Piece::Arc { center: c.center.truncate(), radius: c.radius, start: 0.0, sweep: TAU }),
        EntityKind::Arc(a) => {
            let f = arc_data(a);
            out.push(Piece::Arc { center: f.center, radius: f.radius, start: f.start, sweep: f.sweep });
        }
        EntityKind::LwPolyline(p) => {
            let p = Poly::of(p);
            for i in 0..p.segments() {
                if let Some(f) = p.segment_arc(i) {
                    out.push(Piece::Arc { center: f.center, radius: f.radius, start: f.start, sweep: f.sweep });
                } else if p.pts[i] != p.pts[i + 1] {
                    out.push(Piece::Line(p.pts[i], p.pts[i + 1]));
                }
            }
        }
        EntityKind::Ellipse(_) | EntityKind::Spline(_) => {
            let r = range(&e.kind);
            let mut g = point_at(&e.kind, r.start);
            for i in 1..=CURVE_SAMPLES {
                let f = point_at(&e.kind, r.start + r.length() * i as f64 / CURVE_SAMPLES as f64);
                out.push(Piece::Line(g, f));
                g = f;
            }
        }
        EntityKind::Solid(_) | EntityKind::Face3d(_) | EntityKind::MLine(_) => {
            // their outline (or their elements) as straight segments
            for s in geometry::entity_shapes(drw, e).strokes {
                for w in s.points.windows(2) {
                    out.push(Piece::Line(w[0], w[1]));
                }
            }
        }
        _ => {}
    }
    out
}

/// The points where two pieces cross.
pub fn intersect(p1: &Piece, p2: &Piece) -> Vec<DVec2> {
    match (p1, p2) {
        (Piece::Line(a, b), Piece::Line(c, d)) => line_line(*a, *b, *c, *d).into_iter().collect(),
        (Piece::Line(a, b), arc) | (arc, Piece::Line(a, b)) => line_arc(*a, *b, arc),
        _ => arc_arc(p1, p2),
    }
}

fn line_line(a1: DVec2, a2: DVec2, b1: DVec2, b2: DVec2) -> Option<DVec2> {
    let (d1, d2) = (a2 - a1, b2 - b1);
    let den = d1.perp_dot(d2);
    // parallel
    if den.abs() <= EPS * (d1.x.abs() + d1.y.abs()) * (d2.x.abs() + d2.y.abs()) {
        return None;
    }
    let w = b1 - a1;
    let t = w.perp_dot(d2) / den;
    let u = w.perp_dot(d1) / den;
    if !(-EPS..=1.0 + EPS).contains(&t) || !(-EPS..=1.0 + EPS).contains(&u) {
        return None;
    }
    Some(a1 + d1 * t)
}

fn line_arc(a: DVec2, b: DVec2, arc: &Piece) -> Vec<DVec2> {
    let Piece::Arc { center, radius, .. } = *arc else { return vec![] };
    let d = b - a;
    let f = a - center;
    let qa = d.length_squared();
    if qa == 0.0 {
        return vec![];
    }
    let qb = 2.0 * f.dot(d);
    let qc = f.length_squared() - radius * radius;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < -EPS * qb * qb {
        return vec![];
    }
    let disc = disc.max(0.0).sqrt();
    let mut res = Vec::new();
    for s in [-1.0, 1.0] {
        let t = (-qb + s * disc) / (2.0 * qa);
        if (-EPS..=1.0 + EPS).contains(&t) {
            let x = a + d * t;
            if on_arc(arc, x) {
                res.insert(0, x);
            }
        }
        // tangent: one point only
        if disc == 0.0 {
            break;
        }
    }
    res
}

fn arc_arc(a: &Piece, b: &Piece) -> Vec<DVec2> {
    let (Piece::Arc { center: ca, radius: ra, .. }, Piece::Arc { center: cb, radius: rb, .. }) = (*a, *b) else { return vec![] };
    let d = ca.distance(cb);
    // concentric
    if d == 0.0 || d > ra + rb + EPS * d || d < (ra - rb).abs() - EPS * d {
        return vec![];
    }
    let m = (ra * ra - rb * rb + d * d) / (2.0 * d);
    let h = (ra * ra - m * m).max(0.0).sqrt();
    let p0 = ca + (cb - ca) * m / d;
    let mut res = Vec::new();
    for s in [-1.0, 1.0] {
        let x = p0 + DVec2::new(s * h * (cb.y - ca.y) / d, -s * h * (cb.x - ca.x) / d);
        if on_arc(a, x) && on_arc(b, x) {
            res.insert(0, x);
        }
        if h == 0.0 {
            break;
        }
    }
    res
}

/// The point (which is on the circle) falls inside the arc's sweep.
fn on_arc(arc: &Piece, x: DVec2) -> bool {
    let Piece::Arc { center, start, sweep, .. } = *arc else { return false };
    if sweep >= TAU - EPS {
        return true;
    }
    let a = norm_2pi(ang(x - center) - start);
    a <= sweep + EPS || a >= TAU - EPS
}

fn pieces_bounds(pieces: &[Piece]) -> Option<(DVec2, DVec2)> {
    let mut b: Option<(DVec2, DVec2)> = None;
    let mut add = |lo: DVec2, hi: DVec2| b = Some(b.map_or((lo, hi), |(a, c)| (a.min(lo), c.max(hi))));
    for p in pieces {
        match *p {
            Piece::Line(a, c) => add(a.min(c), a.max(c)),
            Piece::Arc { center, radius, .. } => add(center - DVec2::splat(radius), center + DVec2::splat(radius)),
        }
    }
    b
}

/// The two boxes touch (without a box, they are tried anyway).
fn overlap(a: Option<(DVec2, DVec2)>, b: Option<(DVec2, DVec2)>) -> bool {
    let (Some((a0, a1)), Some((b0, b1))) = (a, b) else { return true };
    !(a0.x > b1.x + 1e-6 || b0.x > a1.x + 1e-6 || a0.y > b1.y + 1e-6 || b0.y > a1.y + 1e-6)
}

// ======================================================== ARCS ========================================================

#[derive(Debug, Clone, Copy)]
struct ArcData {
    center: DVec2,
    radius: f64,
    /// Radians, counterclockwise
    start: f64,
    sweep: f64,
}

fn arc_data(a: &Arc) -> ArcData {
    ArcData { center: a.center.truncate(), radius: a.radius, start: norm_2pi(a.start_angle), sweep: sweep_of(a.start_angle, a.end_angle) }
}

/// The counterclockwise sweep from a0 to a1, more than 0 and up to 2π.
fn sweep_of(a0: f64, a1: f64) -> f64 {
    let s = norm_2pi(a1 - a0);
    if s <= 1e-12 { TAU } else { s }
}

fn norm_2pi(a: f64) -> f64 {
    let a = a - TAU * (a / TAU).floor();
    if a >= TAU { 0.0 } else { a }
}

/// Gambas' `Ang`: the vector's angle, -π to π.
fn ang(v: DVec2) -> f64 {
    v.y.atan2(v.x)
}

/// An angle (from the start) outside the sweep goes to the nearest end.
fn clamp_angle(a: f64, sweep: f64) -> f64 {
    if a <= sweep {
        a
    } else if a - sweep < TAU - a {
        sweep
    } else {
        0.0
    }
}

// ====================================================== ELLIPSES ======================================================

struct EllipseData {
    center: DVec2,
    /// Half axes
    a: f64,
    b: f64,
    /// The start's parametric angle (radians)
    start: f64,
    /// The major axis' direction (unit)
    u: DVec2,
    sweep: f64,
}

impl EllipseData {
    fn point(&self, t: f64) -> DVec2 {
        let (c, s) = (self.a * (self.start + t).cos(), self.b * (self.start + t).sin());
        self.center + DVec2::new(c * self.u.x - s * self.u.y, c * self.u.y + s * self.u.x)
    }
}

fn ellipse_data(e: &Ellipse) -> EllipseData {
    let v = e.major_axis.truncate();
    let (a, u) = if v.length() == 0.0 { (1.0, DVec2::X) } else { (v.length(), v / v.length()) };
    EllipseData { center: e.center.truncate(), a, b: a * e.ratio, start: e.start_param, u, sweep: sweep_of(e.start_param, e.end_param) }
}

// ===================================================== POLYLINES =====================================================

/// A polyline as Gambas keeps it: a closed one repeats its first point at the end.
struct Poly {
    pts: Vec<DVec2>,
    /// The bulge of the segment starting at each point
    bulges: Vec<f64>,
    closed: bool,
}

impl Poly {
    fn of(p: &LwPolyline) -> Poly {
        let mut pts: Vec<DVec2> = p.vertices.iter().map(|v| v.at).collect();
        let mut bulges: Vec<f64> = p.vertices.iter().map(|v| v.bulge).collect();
        let mut closed = p.closed;
        if closed && !pts.is_empty() {
            pts.push(pts[0]);
            bulges.push(0.0);
        } else if pts.len() >= 4 && pts[0] == pts[pts.len() - 1] {
            // without the flag but with the last point on the first (old rectangles were made so)
            closed = true;
        }
        if let Some(b) = bulges.last_mut() {
            *b = 0.0;
        }
        Poly { pts, bulges, closed }
    }

    fn segments(&self) -> usize {
        self.pts.len().saturating_sub(1)
    }

    /// The bulge of segment i (0 if it is straight).
    fn bulge(&self, i: usize) -> f64 {
        let b = self.bulges.get(i).copied().unwrap_or(0.0);
        if b.abs() <= MIN_BULGE { 0.0 } else { b }
    }

    /// The arc of segment i, counterclockwise; None if it is straight.
    fn segment_arc(&self, i: usize) -> Option<ArcData> {
        let b = self.bulge(i);
        let (p, q) = (self.pts[i], self.pts[i + 1]);
        if b == 0.0 || p == q {
            return None;
        }
        let c = arc_center(p, q, b);
        let (mut a0, mut a1) = (ang(p - c), ang(q - c));
        // clockwise: the arc goes from the end to the start
        if b < 0.0 {
            std::mem::swap(&mut a0, &mut a1);
        }
        Some(ArcData { center: c, radius: p.distance(q) * (1.0 + b * b) / (4.0 * b.abs()), start: norm_2pi(a0), sweep: sweep_of(a0, a1) })
    }

    /// The point at the fraction u (0 to 1) of segment i, going from point i to point i + 1.
    fn segment_point(&self, i: usize, u: f64) -> DVec2 {
        let b = self.bulge(i);
        let (p, q) = (self.pts[i], self.pts[i + 1]);
        if b == 0.0 {
            return p + (q - p) * u;
        }
        let c = arc_center(p, q, b);
        let r = c.distance(p);
        // signed angle: counterclockwise positive
        let th = 4.0 * b.atan();
        c + DVec2::from_angle(ang(p - c) + th * u) * r
    }

    /// The fraction (0 to 1) of segment i nearest to x.
    fn segment_param(&self, i: usize, x: DVec2) -> f64 {
        let (p, q) = (self.pts[i], self.pts[i + 1]);
        let d = q - p;
        let b = self.bulge(i);
        if b == 0.0 {
            if d == DVec2::ZERO {
                return 0.0;
            }
            return ((x - p).dot(d) / d.length_squared()).clamp(0.0, 1.0);
        }
        let c = arc_center(p, q, b);
        let th = 4.0 * b.atan();
        let a = ang(x - c) - ang(p - c);
        if th > 0.0 { clamp_angle(norm_2pi(a), th) / th } else { clamp_angle(norm_2pi(-a), -th) / -th }
    }

    fn point_at(&self, t: f64) -> DVec2 {
        let n = self.segments();
        if n == 0 {
            return self.pts.first().copied().unwrap_or_default();
        }
        let t = if self.closed && t > n as f64 { t - n as f64 } else { t };
        let i = (t.floor().max(0.0) as usize).min(n - 1);
        self.segment_point(i, t - i as f64)
    }

    fn param_at(&self, x: DVec2) -> f64 {
        let mut best = (f64::MAX, 0.0);
        for i in 0..self.segments() {
            let u = self.segment_param(i, x);
            let d = self.segment_point(i, u).distance_squared(x);
            if d < best.0 {
                best = (d, i as f64 + u);
            }
        }
        best.1
    }

    /// The part between parameters a and b (in closed ones b may go past the end), open; split arcs take the
    /// bulge of their piece.
    fn part(&self, p: &LwPolyline, a: f64, b: f64) -> LwPolyline {
        let n = self.segments().max(1);
        let mut vertices = Vec::new();
        let mut cur = a;
        while cur < b - 1e-12 {
            let i = cur.floor();
            let end = b.min(i + 1.0);
            let b0 = self.bulge(i as usize % n);
            // bulge = tan(angle / 4)
            let bulge = if b0 != 0.0 { (b0.atan() * (end - cur)).tan() } else { 0.0 };
            vertices.push(LwVertex { at: self.point_at(cur), bulge, ..Default::default() });
            cur = end;
        }
        vertices.push(LwVertex { at: self.point_at(b), ..Default::default() });
        LwPolyline { vertices, closed: false, elevation: p.elevation, constant_width: p.constant_width }
    }

    /// 1 if x is on the polyline's left (going along its vertices), -1 if on its right.
    fn side(&self, x: DVec2) -> f64 {
        let n = self.segments();
        if n == 0 {
            return 1.0;
        }
        let t = self.param_at(x);
        let i = (t.floor().max(0.0) as usize).min(n - 1);
        let u = t - i as f64;
        // the tangent there, by difference
        let tangent = self.segment_point(i, (u + 1e-4).min(1.0)) - self.segment_point(i, (u - 1e-4).max(0.0));
        if tangent.perp_dot(x - self.segment_point(i, u)) >= 0.0 { 1.0 } else { -1.0 }
    }

    /// The parallel polyline at distance s (positive on the left). Straight segments that follow each other join
    /// where they cross; arcs change radius and keep their bulge (the angle doesn't change).
    fn offset(&self, p: &LwPolyline, s: f64) -> Result<LwPolyline, String> {
        // segments of no length don't count
        let segs: Vec<usize> = (0..self.segments()).filter(|&i| self.pts[i] != self.pts[i + 1]).collect();
        let n = segs.len();
        if n == 0 {
            return Err("The polyline has no length".into());
        }
        let (mut starts, mut ends, mut bulges) = (Vec::new(), Vec::new(), Vec::new());
        for &i in &segs {
            let b = self.bulge(i);
            let (a, q) = (self.pts[i], self.pts[i + 1]);
            if b == 0.0 {
                let normal = (q - a).perp() / a.distance(q);
                starts.push(a + normal * s);
                ends.push(q + normal * s);
            } else {
                let c = arc_center(a, q, b);
                let r = c.distance(a);
                // going counterclockwise the left is toward the center
                let r2 = if b > 0.0 { r - s } else { r + s };
                if r2 <= 0.0 {
                    return Err("The distance is larger than the radius of an arc".into());
                }
                starts.push(c + (a - c) * r2 / r);
                ends.push(c + (q - c) * r2 / r);
            }
            bulges.push(b);
        }
        // corners: two straight segments are cut where their parallels cross
        for j in 0..n {
            if j == n - 1 && !self.closed {
                break;
            }
            let i = (j + 1) % n;
            if bulges[j] == 0.0 && bulges[i] == 0.0 {
                if let Some(c) = line_cross(starts[j], ends[j], starts[i], ends[i]) {
                    ends[j] = c;
                    starts[i] = c;
                }
            }
        }
        let mut vertices = Vec::new();
        for j in 0..n {
            vertices.push(LwVertex { at: starts[j], bulge: bulges[j], ..Default::default() });
            // if the next segment doesn't start where this one ends (after an arc), a straight one joins them
            if j < n - 1 || self.closed {
                if ends[j].distance(starts[(j + 1) % n]) > 1e-9 {
                    vertices.push(LwVertex { at: ends[j], ..Default::default() });
                }
            }
        }
        if !self.closed {
            vertices.push(LwVertex { at: ends[n - 1], ..Default::default() });
        }
        Ok(LwPolyline { vertices, closed: self.closed, elevation: p.elevation, constant_width: p.constant_width })
    }
}

/// The center of the arc from p to q with bulge b: on the chord's perpendicular bisector, on the left when it goes
/// counterclockwise (b > 0).
fn arc_center(p: DVec2, q: DVec2, b: f64) -> DVec2 {
    let d = q - p;
    let f = (1.0 - b * b) / (4.0 * b);
    (p + q) / 2.0 + DVec2::new(-d.y, d.x) * f
}

/// Where the (endless) lines a1-a2 and b1-b2 cross; None if parallel.
fn line_cross(a1: DVec2, a2: DVec2, b1: DVec2, b2: DVec2) -> Option<DVec2> {
    let (d1, d2) = (a2 - a1, b2 - b1);
    let den = d1.perp_dot(d2);
    if den.abs() <= 1e-9 * (d1.length_squared() * d2.length_squared()).sqrt() {
        return None;
    }
    let t = (b1 - a1).perp_dot(d2) / den;
    Some(a1 + d1 * t)
}

// ====================================================== SPLINES ======================================================

/// Its knots, or uniform clamped ones when it has none that fit (Gambas' `UniformKnots`).
fn knots(sp: &Spline) -> Vec<f64> {
    let n = sp.control_points.len();
    let p = sp.degree.max(1) as usize;
    if sp.knots.len() == n + p + 1 {
        return sp.knots.clone();
    }
    if n <= p {
        return vec![];
    }
    let mut k = vec![0.0; p + 1];
    k.extend((1..n - p).map(|i| i as f64 / (n - p) as f64));
    k.extend(std::iter::repeat_n(1.0, p + 1));
    k
}

fn weights(sp: &Spline) -> Option<&[f64]> {
    (sp.weights.len() == sp.control_points.len()).then_some(&sp.weights[..])
}

/// The point at t, by de Boor's algorithm.
fn spline_point(sp: &Spline, t: f64) -> DVec2 {
    let p = sp.degree.max(1) as usize;
    let n = sp.control_points.len();
    let u = knots(sp);
    if n <= p || u.len() != n + p + 1 {
        return sp.control_points.first().map_or(DVec2::ZERO, |c| c.truncate());
    }
    let w = weights(sp);
    let mut k = p;
    while k + 1 < n && u[k + 1] <= t {
        k += 1;
    }
    let mut d: Vec<(DVec3, f64)> = (0..=p)
        .map(|j| {
            let i = j + k - p;
            let wi = w.map_or(1.0, |w| w[i]);
            (sp.control_points[i] * wi, wi)
        })
        .collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let i = j + k - p;
            let den = u[i + p + 1 - r] - u[i];
            let alpha = if den == 0.0 { 0.0 } else { (t - u[i]) / den };
            d[j] = (d[j - 1].0 * (1.0 - alpha) + d[j].0 * alpha, d[j - 1].1 * (1.0 - alpha) + d[j].1 * alpha);
        }
    }
    let (q, w) = d[p];
    (if w != 0.0 { q / w } else { q }).truncate()
}

/// The part of the spline from a to b, split by knot insertion (the curve doesn't change). Its fit points and
/// tangents go (they aren't this curve's any more); so do the closed and periodic flags (a deliberate difference:
/// Gambas keeps them).
fn spline_part(sp: &Spline, a: f64, b: f64) -> Spline {
    let mut out = sp.clone();
    out.knots = knots(sp);
    let n = out.control_points.len();
    if b < out.knots[n] - 1e-12 {
        out = spline_split(&out, b).0;
    }
    let p = out.degree.max(1) as usize;
    if a > out.knots[p] + 1e-12 {
        out = spline_split(&out, a).1;
    }
    out.fit_points.clear();
    out.start_tangent = None;
    out.end_tangent = None;
    out.flags &= !3;
    out
}

/// Splits the spline at t: (before, after). t is inserted until it is there p times (Boehm's algorithm, in
/// homogeneous coordinates if it has weights).
fn spline_split(sp: &Spline, t: f64) -> (Spline, Spline) {
    let p = sp.degree.max(1) as usize;
    let mut u = knots(sp);
    let w = weights(sp);
    let mut n = sp.control_points.len();
    // homogeneous points: x*w, y*w, z*w, w
    let mut pw: Vec<(DVec3, f64)> = (0..n)
        .map(|i| {
            let wi = w.map_or(1.0, |w| w[i]);
            (sp.control_points[i] * wi, wi)
        })
        .collect();
    let s = u.iter().filter(|&&x| (x - t).abs() <= 1e-12).count();
    for _ in s..p {
        // the span k: u[k] <= t < u[k + 1] (the last if t is a repeated knot)
        let mut k = p;
        while k + 1 < n && u[k + 1] <= t {
            k += 1;
        }
        let mut q = Vec::with_capacity(n + 1);
        for i in 0..=n {
            if i + p <= k {
                q.push(pw[i]);
            } else if i > k {
                q.push(pw[i - 1]);
            } else {
                let alpha = if u[i + p] == u[i] { 0.0 } else { (t - u[i]) / (u[i + p] - u[i]) };
                q.push((pw[i].0 * alpha + pw[i - 1].0 * (1.0 - alpha), pw[i].1 * alpha + pw[i - 1].1 * (1.0 - alpha)));
            }
        }
        u.insert(k + 1, t);
        pw = q;
        n += 1;
    }
    // now t is there p times: the left takes the points up to f - 1 and the right from f - 1
    let f = u.iter().position(|&x| x >= t - 1e-12).unwrap_or(u.len()).max(1);
    let from_homogeneous = |s: &mut Spline, range: std::ops::RangeInclusive<usize>| {
        s.control_points = range.clone().map(|i| if pw[i].1 != 0.0 { pw[i].0 / pw[i].1 } else { pw[i].0 }).collect();
        s.weights = if w.is_some() { range.map(|i| if pw[i].1 != 0.0 { pw[i].1 } else { 1.0 }).collect() } else { vec![] };
    };
    let (mut left, mut right) = (sp.clone(), sp.clone());
    left.knots = u[..f + p].to_vec();
    left.knots.push(t);
    right.knots = std::iter::once(t).chain(u[f..].iter().copied()).collect();
    from_homogeneous(&mut left, 0..=f - 1);
    from_homogeneous(&mut right, f - 1..=n - 1);
    (left, right)
}

/// The parallel spline, as a polyline: points of the curve moved along its normal.
fn offset_spline(k: &EntityKind, sp: &Spline, d: f64, x: DVec2) -> Result<LwPolyline, String> {
    let r = range(k);
    let n = 200;
    let h = r.length() / n as f64 / 10.0;
    let tangent = |t: f64| spline_point(sp, (t + h).min(r.end)) - spline_point(sp, (t - h).max(r.start));
    // the side: by the tangent at the point nearest to the click
    let t = param_at(k, x);
    let cross = tangent(t).perp_dot(x - spline_point(sp, t));
    let side = if cross == 0.0 { 1.0 } else { cross.signum() };
    let mut vertices = Vec::new();
    for i in 0..=n {
        let t = r.start + r.length() * i as f64 / n as f64;
        let g = tangent(t);
        if g.length() == 0.0 {
            continue;
        }
        vertices.push(LwVertex { at: spline_point(sp, t) + g.perp() / g.length() * d * side, ..Default::default() });
    }
    if vertices.len() < 2 {
        return Err("The spline has no length".into());
    }
    Ok(LwPolyline { vertices, closed: false, elevation: 0.0, constant_width: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Circle, Line};
    use std::f64::consts::PI;

    fn ent(drw: &mut Drawing, kind: EntityKind) -> Entity {
        Entity {
            handle: drw.new_handle(),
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

    fn line(a: (f64, f64), b: (f64, f64)) -> EntityKind {
        EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) })
    }

    fn poly(pts: &[(f64, f64, f64)], closed: bool) -> EntityKind {
        EntityKind::LwPolyline(LwPolyline {
            vertices: pts.iter().map(|&(x, y, b)| LwVertex { at: DVec2::new(x, y), bulge: b, ..Default::default() }).collect(),
            closed,
            elevation: 0.0,
            constant_width: 0.0,
        })
    }

    fn near(a: DVec2, b: (f64, f64)) -> bool {
        a.distance(DVec2::new(b.0, b.1)) < 1e-7
    }

    #[test]
    fn a_line_trimmed_between_two_cutters() {
        let mut drw = Drawing::blank();
        let target = ent(&mut drw, line((0.0, 0.0), (10.0, 0.0)));
        let c1 = ent(&mut drw, line((3.0, -1.0), (3.0, 1.0)));
        let c2 = ent(&mut drw, EntityKind::Circle(Circle { center: DVec3::new(7.0, 0.0, 0.0), radius: 1.0 }));
        let cuts = crossings(&drw, &target, &[&c1, &c2, &target]);
        assert_eq!(cuts.len(), 3);
        assert!((cuts[0] - 0.3).abs() < 1e-12 && (cuts[1] - 0.6).abs() < 1e-12 && (cuts[2] - 0.8).abs() < 1e-12);
        // clicked at x = 4.5: 3 to 6 goes
        let keep = trim_ranges(&target.kind, &cuts, 0.45).unwrap();
        let parts = apply_ranges(&mut drw, &target, &keep);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].handle, target.handle);
        assert_ne!(parts[1].handle, target.handle);
        let EntityKind::Line(l) = &parts[1].kind else { panic!() };
        assert!(near(l.start.truncate(), (6.0, 0.0)) && near(l.end.truncate(), (10.0, 0.0)));
        // clicked at the end beyond the circle: only 8 to 10 goes
        let keep = trim_ranges(&target.kind, &cuts, 0.9).unwrap();
        assert_eq!(keep, vec![[0.0, 0.8]]);
        // nothing cuts there
        assert!(trim_ranges(&target.kind, &[], 0.5).is_none());
    }

    #[test]
    fn a_circle_needs_two_cuts_and_keeps_the_far_side() {
        let c = EntityKind::Circle(Circle { center: DVec3::ZERO, radius: 2.0 });
        assert!(trim_ranges(&c, &[1.0], 0.5).is_none());
        // cuts at 0 and π/2, clicked at π/4: the arc from π/2 round to 2π stays
        let keep = trim_ranges(&c, &[0.0, PI / 2.0], PI / 4.0).unwrap();
        let Some(EntityKind::Arc(a)) = part(&c, keep[0][0], keep[0][1]) else { panic!() };
        assert!((a.start_angle - PI / 2.0).abs() < 1e-12 && a.end_angle.abs() < 1e-12, "{a:?}");
    }

    #[test]
    fn polylines_part_offset_and_follow_their_arcs() {
        // a square 0..10 with a half circle bulging out on its right side
        let sq = poly(&[(0.0, 0.0, 0.0), (10.0, 0.0, 1.0), (10.0, 10.0, 0.0), (0.0, 10.0, 0.0)], true);
        assert_eq!(range(&sq), Range { start: 0.0, end: 4.0, closed: true });
        // the half circle's middle: center (10, 5), radius 5, at its right
        assert!(near(point_at(&sq, 1.5), (15.0, 5.0)));
        assert!((param_at(&sq, DVec2::new(16.0, 5.0)) - 1.5).abs() < 1e-9);
        // a part that goes past the end: from the left side's middle round to the bottom's middle
        let Some(EntityKind::LwPolyline(p)) = part(&sq, 3.5, 4.5) else { panic!() };
        assert_eq!(p.vertices.len(), 3);
        assert!(near(p.vertices[0].at, (0.0, 5.0)) && near(p.vertices[1].at, (0.0, 0.0)) && near(p.vertices[2].at, (5.0, 0.0)));
        // half of the arc: a quarter circle, bulge tan(π/8)
        let Some(EntityKind::LwPolyline(p)) = part(&sq, 1.0, 1.5) else { panic!() };
        assert!((p.vertices[0].bulge - (PI / 8.0).tan()).abs() < 1e-12);
        // offset 1 inward (the square goes counterclockwise: inside is its left)
        let Ok(EntityKind::LwPolyline(o)) = offset(&sq, 1.0, DVec2::new(5.0, 5.0)) else { panic!() };
        assert!(o.closed);
        assert!(near(o.vertices[0].at, (1.0, 1.0)), "{:?}", o.vertices);
        // the arc: radius 4, from (10, 1) round to (10, 9): the bottom side ends where the arc starts
        assert!(o.vertices.iter().any(|v| near(v.at, (10.0, 1.0)) && v.bulge == 1.0));
        assert!(o.vertices.iter().any(|v| near(v.at, (1.0, 9.0))));
        // too far into the arc
        assert!(offset(&sq, 6.0, DVec2::new(5.0, 5.0)).is_err());
    }

    #[test]
    fn offsets_of_lines_circles_and_ellipses() {
        let l = line((0.0, 0.0), (10.0, 0.0));
        let Ok(EntityKind::Line(o)) = offset(&l, 2.0, DVec2::new(5.0, -3.0)) else { panic!() };
        assert!(near(o.start.truncate(), (0.0, -2.0)) && near(o.end.truncate(), (10.0, -2.0)));
        let c = EntityKind::Circle(Circle { center: DVec3::ZERO, radius: 2.0 });
        assert!(matches!(offset(&c, 1.0, DVec2::new(0.5, 0.0)), Ok(EntityKind::Circle(Circle { radius, .. })) if radius == 1.0));
        assert!(offset(&c, 3.0, DVec2::new(0.5, 0.0)).is_err());
        let e = EntityKind::Ellipse(Ellipse { center: DVec3::ZERO, major_axis: DVec3::new(0.0, 4.0, 0.0), ratio: 0.5, start_param: 0.0, end_param: TAU });
        let Ok(EntityKind::Ellipse(o)) = offset(&e, 1.0, DVec2::new(10.0, 0.0)) else { panic!() };
        assert!((o.major_axis.y - 5.0).abs() < 1e-12 && (o.ratio - 3.0 / 5.0).abs() < 1e-12);
        // the ellipse's parameter: the end of its minor axis on +X side is at t = 3π/2 (the major axis is +Y)
        assert!((param_at(&e, DVec2::new(2.0, 0.0)) - 1.5 * PI).abs() < 1e-9);
    }

    #[test]
    fn splines_split_without_changing_the_curve() {
        let sp = Spline {
            degree: 3,
            flags: 8,
            knots: vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0],
            knot_tolerance: 0.0,
            control_points: [(0.0, 0.0), (1.0, 2.0), (3.0, 3.0), (4.0, 0.0), (6.0, 1.0)].iter().map(|&(x, y)| DVec3::new(x, y, 0.0)).collect(),
            control_tolerance: 0.0,
            weights: vec![],
            fit_points: vec![],
            fit_tolerance: 0.0,
            start_tangent: None,
            end_tangent: None,
        };
        let k = EntityKind::Spline(sp.clone());
        let Some(EntityKind::Spline(piece)) = part(&k, 0.3, 0.8) else { panic!() };
        let pk = EntityKind::Spline(piece.clone());
        let r = range(&pk);
        assert!((r.start - 0.3).abs() < 1e-12 && (r.end - 0.8).abs() < 1e-12);
        assert_eq!(piece.knots.len(), piece.control_points.len() + 4);
        for i in 0..=10 {
            let t = 0.3 + 0.05 * i as f64;
            assert!(point_at(&pk, t).distance(point_at(&k, t)) < 1e-9, "at {t}");
        }
        // the point nearest to one on the curve is that one
        let p = point_at(&k, 0.62);
        assert!((param_at(&k, p) - 0.62).abs() < 1e-6);
    }
}
