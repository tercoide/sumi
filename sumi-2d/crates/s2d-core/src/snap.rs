//! Object snaps (Gambas' `clsMouseTracking.CheckPOI3D`): the points of interest of what is drawn near the mouse.
//!
//! The fixed ones (ends, middles, centers, quadrants, a block's or text's insertion point, a point) come from each
//! entity's own data and are listed once per change of the drawing; intersections, perpendicular feet and the
//! nearest point are found on the strokes that are drawn, as Gambas does with its paths (arcs to 1/64 of a turn).
//! The closest point within the tolerance wins; "nearest" only when nothing else is in reach.

use std::f64::consts::{FRAC_PI_2, TAU};

use glam::DVec2;

use crate::entity::LwVertex;
use crate::geometry::Shapes;
use crate::{Drawing, EntityKind};

/// The kinds of snap, as bits for the modes that are on (Gambas' `poi…` constants).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapKind {
    End = 1,
    Mid = 2,
    Quadrant = 4,
    Center = 16,
    Intersection = 32,
    Perpendicular = 64,
    Nearest = 128,
    /// An insertion point (blocks, texts) or a POINT
    Node = 256,
    /// From the tool's last point to a circle or arc
    Tangent = 512,
}

impl SnapKind {
    pub const ALL: [SnapKind; 9] = [
        SnapKind::End,
        SnapKind::Mid,
        SnapKind::Center,
        SnapKind::Quadrant,
        SnapKind::Intersection,
        SnapKind::Perpendicular,
        SnapKind::Nearest,
        SnapKind::Node,
        SnapKind::Tangent,
    ];

    pub fn bit(self) -> u32 {
        self as u32
    }

    pub fn name(self) -> &'static str {
        match self {
            SnapKind::End => "End",
            SnapKind::Mid => "Mid",
            SnapKind::Quadrant => "Quad",
            SnapKind::Center => "Center",
            SnapKind::Intersection => "Inter",
            SnapKind::Perpendicular => "Perp",
            SnapKind::Nearest => "Near",
            SnapKind::Node => "Node",
            SnapKind::Tangent => "Tan",
        }
    }
}

/// The modes on by default: ends, middles, centers, intersections and insertion points.
pub const DEFAULT_MODES: u32 = 1 | 2 | 16 | 32 | 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapPoint {
    pub at: DVec2,
    pub kind: SnapKind,
}

fn arc_points(out: &mut Vec<SnapPoint>, c: DVec2, r: f64, start: f64, end: f64, ends: bool) {
    let mut e = end;
    while e <= start {
        e += TAU;
    }
    let at = |a: f64| c + DVec2::new(a.cos(), a.sin()) * r;
    if ends {
        out.push(SnapPoint { at: at(start), kind: SnapKind::End });
        out.push(SnapPoint { at: at(e), kind: SnapKind::End });
    }
    out.push(SnapPoint { at: at((start + e) / 2.0), kind: SnapKind::Mid });
    out.push(SnapPoint { at: c, kind: SnapKind::Center });
    for k in 0..8 {
        let q = k as f64 * FRAC_PI_2;
        if q >= start - 1e-12 && q <= e + 1e-12 {
            out.push(SnapPoint { at: at(q), kind: SnapKind::Quadrant });
        }
    }
}

fn polyline_points(out: &mut Vec<SnapPoint>, vs: &[LwVertex], closed: bool) {
    let n = vs.len();
    for v in vs {
        out.push(SnapPoint { at: v.at, kind: SnapKind::End });
    }
    let segments = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segments {
        let (a, b) = (vs[i], vs[(i + 1) % n]);
        if a.bulge.abs() < 1e-12 {
            out.push(SnapPoint { at: (a.at + b.at) / 2.0, kind: SnapKind::Mid });
            continue;
        }
        // an arc: its middle is the bulge's height off the chord's middle; its center from the included angle
        let chord = b.at - a.at;
        let len = chord.length();
        if len == 0.0 {
            continue;
        }
        let normal = DVec2::new(chord.y, -chord.x) / len;
        let sagitta = a.bulge * len / 2.0;
        out.push(SnapPoint { at: (a.at + b.at) / 2.0 + normal * sagitta, kind: SnapKind::Mid });
        // the center is a radius back from the arc's middle (radius and sagitta signed as the bulge)
        let theta = 4.0 * a.bulge.atan();
        let r = len / (2.0 * (theta / 2.0).sin());
        out.push(SnapPoint { at: (a.at + b.at) / 2.0 + normal * (sagitta - r), kind: SnapKind::Center });
    }
}

/// The fixed snap points of a block's entities (a sheet's).
pub fn points(drw: &Drawing, block: &str) -> Vec<SnapPoint> {
    let mut out = Vec::new();
    let Some(b) = drw.blocks.get(block) else { return out };
    for e in b.entities.values() {
        entity_points(drw, e, &mut out);
    }
    out
}

/// The fixed snap points of one entity of a sheet, added to `out` (none if it isn't shown)
pub fn entity_points(drw: &Drawing, e: &crate::Entity, out: &mut Vec<SnapPoint>) {
    {
        if !e.visible || drw.layers.get(&e.layer).is_some_and(|l| !l.visible || l.frozen) {
            return;
        }
        let mut e = e.clone();
        e.to_world();
        let p = |v: glam::DVec3| v.truncate();
        let mut push = |at: DVec2, kind: SnapKind| out.push(SnapPoint { at, kind });
        match &e.kind {
            EntityKind::Line(l) => {
                push(p(l.start), SnapKind::End);
                push(p(l.end), SnapKind::End);
                push((p(l.start) + p(l.end)) / 2.0, SnapKind::Mid);
            }
            EntityKind::Ray(r) => push(p(r.base), SnapKind::End),
            EntityKind::Point(pt) => push(p(pt.at), SnapKind::Node),
            EntityKind::Circle(c) => arc_points(out, p(c.center), c.radius, 0.0, TAU, false),
            EntityKind::Arc(a) => arc_points(out, p(a.center), a.radius, a.start_angle, a.end_angle, true),
            EntityKind::Ellipse(el) => {
                let (c, m) = (p(el.center), p(el.major_axis));
                let minor = DVec2::new(-m.y, m.x) * el.ratio;
                push(c, SnapKind::Center);
                for q in [m, -m, minor, -minor] {
                    push(c + q, SnapKind::Quadrant);
                }
            }
            EntityKind::LwPolyline(l) => polyline_points(out, &l.vertices, l.closed),
            EntityKind::Polyline(l) => {
                let vs: Vec<LwVertex> = l.vertices.iter().map(|v| LwVertex { at: p(v.at), bulge: v.bulge, ..Default::default() }).collect();
                polyline_points(out, &vs, l.closed());
            }
            EntityKind::Spline(s) => {
                let pts = if s.fit_points.is_empty() { &s.control_points } else { &s.fit_points };
                if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
                    push(p(*a), SnapKind::End);
                    push(p(*b), SnapKind::End);
                }
            }
            EntityKind::Solid(s) => s.corners.iter().for_each(|c| push(p(*c), SnapKind::End)),
            EntityKind::Face3d(f) => f.corners.iter().for_each(|c| push(p(*c), SnapKind::End)),
            EntityKind::MText(m) => push(p(m.at), SnapKind::Node),
            EntityKind::Attdef(a) | EntityKind::Attrib(a) => push(p(a.at), SnapKind::Node),
            EntityKind::Insert(i) | EntityKind::Table(i) => push(p(i.at), SnapKind::Node),
            EntityKind::Dimension(d) => {
                for k in [0, 3, 4] {
                    if d.points[k] != glam::DVec3::ZERO {
                        push(p(d.points[k]), SnapKind::Node);
                    }
                }
            }
            EntityKind::MLine(m) => m.vertices.iter().for_each(|v| push(p(v.at), SnapKind::End)),
            _ => {}
        }
    }
}

fn foot(p: DVec2, a: DVec2, b: DVec2) -> (DVec2, f64) {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { (p - a).dot(ab) / ab.length_squared() } else { 0.0 };
    (a + ab * t, t)
}

fn cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<DVec2> {
    let (r, s) = (b - a, d - c);
    let den = r.perp_dot(s);
    if den.abs() < 1e-15 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    ((-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u)).then(|| a + r * t)
}

/// The snap point for the mouse at `p`: the closest of the modes that are on within `tolerance` (drawing units).
/// `from` is the tool's last point, for the perpendicular foot.
pub fn find(fixed: &[SnapPoint], shapes: &Shapes, p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
    find_parts(&[(fixed, shapes)], p, tolerance, modes, from)
}

/// `find` over a drawing kept in parts (each its fixed points and shapes; the caller leaves out those far from
/// the mouse): what crosses between parts is found as within one.
pub fn find_parts(parts: &[(&[SnapPoint], &Shapes)], p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
    let on = |k: SnapKind| modes & k.bit() != 0;
    let mut best: Option<(f64, SnapPoint)> = None;
    let offer = |sp: SnapPoint, best: &mut Option<(f64, SnapPoint)>| {
        let d = sp.at.distance(p);
        if d <= tolerance && best.is_none_or(|(bd, _)| d < bd) {
            *best = Some((d, sp));
        }
    };
    for sp in parts.iter().flat_map(|(fixed, _)| fixed.iter()) {
        if on(sp.kind) {
            offer(*sp, &mut best);
        }
    }
    // the segments in reach of the mouse
    let wants = on(SnapKind::Intersection) || on(SnapKind::Perpendicular) || on(SnapKind::Nearest);
    if wants {
        // each segment with its stroke (part, index): pieces of one stroke don't cross
        let near: Vec<(DVec2, DVec2, (usize, usize))> = parts
            .iter()
            .enumerate()
            .flat_map(|(k, (_, shapes))| shapes.strokes.iter().enumerate().map(move |(i, s)| (k, i, s)))
            .flat_map(|(k, i, s)| s.points.windows(2).map(move |w| (w[0], w[1], (k, i))))
            .filter(|(a, b, _)| foot_distance(p, *a, *b) <= tolerance)
            .take(2000)
            .collect();
        if on(SnapKind::Intersection) {
            for (i, (a, b, si)) in near.iter().enumerate() {
                for (c, d, sj) in &near[i + 1..] {
                    // pieces of one stroke meet at its vertices: those aren't intersections
                    if si == sj {
                        continue;
                    }
                    if let Some(x) = cross(*a, *b, *c, *d) {
                        offer(SnapPoint { at: x, kind: SnapKind::Intersection }, &mut best);
                    }
                }
            }
        }
        if let (true, Some(f)) = (on(SnapKind::Perpendicular), from) {
            for (a, b, _) in &near {
                let (q, t) = foot(f, *a, *b);
                if (0.0..=1.0).contains(&t) {
                    offer(SnapPoint { at: q, kind: SnapKind::Perpendicular }, &mut best);
                }
            }
        }
        if best.is_none() && on(SnapKind::Nearest) {
            for (a, b, _) in &near {
                let (q, t) = foot(p, *a, *b);
                let q = if t < 0.0 { *a } else if t > 1.0 { *b } else { q };
                offer(SnapPoint { at: q, kind: SnapKind::Nearest }, &mut best);
            }
        }
    }
    best.map(|(_, sp)| sp)
}

fn foot_distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let (q, t) = foot(p, a, b);
    if t < 0.0 {
        p.distance(a)
    } else if t > 1.0 {
        p.distance(b)
    } else {
        p.distance(q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Stroke;
    use crate::Handle;

    fn stroke(a: DVec2, b: DVec2) -> Stroke {
        Stroke { points: vec![a, b], rgb: [255; 3], owner: Handle(1), width: 0.25, pen: 0.0 }
    }

    #[test]
    fn bulge_middle_and_center() {
        // a half circle of radius 1 from (0,0) to (2,0), counterclockwise (bulge 1): below the chord
        let mut out = Vec::new();
        polyline_points(&mut out, &[LwVertex { at: DVec2::ZERO, bulge: 1.0, ..Default::default() }, LwVertex { at: DVec2::new(2.0, 0.0), ..Default::default() }], false);
        let mid = out.iter().find(|s| s.kind == SnapKind::Mid).unwrap().at;
        let center = out.iter().find(|s| s.kind == SnapKind::Center).unwrap().at;
        assert!(mid.distance(DVec2::new(1.0, -1.0)) < 1e-9, "{mid}");
        assert!(center.distance(DVec2::new(1.0, 0.0)) < 1e-9, "{center}");
    }

    #[test]
    fn intersection_beats_nearest_and_ends_beat_intersections() {
        let shapes = Shapes {
            strokes: vec![stroke(DVec2::new(-1.0, 0.0), DVec2::new(1.0, 0.0)), stroke(DVec2::new(0.0, -1.0), DVec2::new(0.0, 1.0))],
            ..Default::default()
        };
        let all = u32::MAX;
        let s = find(&[], &shapes, DVec2::new(0.05, 0.05), 0.2, all, None).unwrap();
        assert_eq!((s.kind, s.at), (SnapKind::Intersection, DVec2::ZERO));
        let fixed = [SnapPoint { at: DVec2::new(0.1, 0.0), kind: SnapKind::End }];
        let s = find(&fixed, &shapes, DVec2::new(0.1, 0.02), 0.2, all, None).unwrap();
        assert_eq!(s.kind, SnapKind::End);
        // only nearest on: the foot on the closer line
        let s = find(&[], &shapes, DVec2::new(0.5, 0.05), 0.2, SnapKind::Nearest.bit(), None).unwrap();
        assert_eq!(s.at, DVec2::new(0.5, 0.0));
    }
}

/// The tangent points from `from` to a circle or arc (center, radius, start and end angles; a whole circle when the
/// angles are None), as Gambas' `TangentPoint`: none when `from` is inside or on it.
pub fn tangent_points(center: DVec2, radius: f64, range: Option<(f64, f64)>, from: DVec2) -> Vec<DVec2> {
    let d = from - center;
    let dist = d.length();
    if radius <= 0.0 || dist <= radius * (1.0 + 1e-9) {
        return vec![];
    }
    let along = radius * radius / dist / dist;
    let across = radius * (dist * dist - radius * radius).sqrt() / dist / dist;
    [-1.0, 1.0]
        .into_iter()
        .map(|i| center + d * along + DVec2::new(-d.y, d.x) * (i * across))
        .filter(|q| match range {
            None => true,
            Some((a, b)) => {
                let ang = (q.y - center.y).atan2(q.x - center.x).rem_euclid(TAU);
                let (a, b) = (a.rem_euclid(TAU), b.rem_euclid(TAU));
                if a <= b { ang >= a - 1e-9 && ang <= b + 1e-9 } else { ang >= a - 1e-9 || ang <= b + 1e-9 }
            }
        })
        .collect()
}

#[cfg(test)]
mod tangent_tests {
    use super::*;

    #[test]
    fn tangent_from_a_point() {
        // unit circle, from (2,0): the points are at x = 1/2, y = +-sqrt(3)/2
        let t = tangent_points(DVec2::ZERO, 1.0, None, DVec2::new(2.0, 0.0));
        assert_eq!(t.len(), 2);
        for q in t {
            assert!((q.x - 0.5).abs() < 1e-9 && (q.y.abs() - 0.75f64.sqrt()).abs() < 1e-9, "{q}");
        }
        assert!(tangent_points(DVec2::ZERO, 1.0, None, DVec2::new(0.5, 0.0)).is_empty());
        // an arc over the upper half only
        assert_eq!(tangent_points(DVec2::ZERO, 1.0, Some((0.0, std::f64::consts::PI)), DVec2::new(2.0, 0.0)).len(), 1);
    }
}
