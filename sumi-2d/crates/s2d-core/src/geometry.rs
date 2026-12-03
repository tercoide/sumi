//! What the screen draws: each entity as world-space line strips with its colour (Gambas' `MakePolyLine`),
//! INSERTs and dimensions through their blocks.
//!
//! Colours resolve as Gambas does: 256 ByLayer takes the layer's, 0 ByBlock the INSERT's, and an entity on layer
//! "0" inside a block takes the INSERT's layer. Entities on hidden or frozen layers are left out.
//!
//! Not drawn yet: texts (they need the fonts), hatch fills, point markers, line types and widths.

use std::f64::consts::TAU;

use glam::{DAffine2, DVec2};

use crate::entity::{Arc, HatchEdge, LwVertex, MLine, Spline};
use crate::{color, Drawing, Entity, EntityKind};

/// One stroke: connected points in world coordinates and its colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<DVec2>,
    pub rgb: [u8; 3],
}

/// Angle step of arcs and curves: 64 segments a full turn (Gambas' arc density works by length; this is enough
/// for a first view and is refined with the zoom later).
const STEP: f64 = TAU / 64.0;

/// How deep INSERTs nest before giving up (a block that inserts itself).
const MAX_DEPTH: usize = 16;

/// The strokes of a block's entities (a sheet's, normally), in world coordinates.
pub fn strokes(drw: &Drawing, block: &str) -> Vec<Stroke> {
    let mut out = Vec::new();
    if let Some(b) = drw.blocks.get(block) {
        let ctx = Ctx { transform: DAffine2::IDENTITY, color: 7, layer: "0" };
        for e in b.entities.values() {
            entity(drw, e, &ctx, 0, &mut out);
        }
    }
    out
}

/// What an INSERT passes to the entities of its block.
struct Ctx<'a> {
    transform: DAffine2,
    /// The INSERT's colour index, for ByBlock
    color: i32,
    /// The INSERT's layer, for entities on layer "0"
    layer: &'a str,
}

fn entity(drw: &Drawing, e: &Entity, ctx: &Ctx, depth: usize, out: &mut Vec<Stroke>) {
    if !e.visible {
        return;
    }
    let layer_name = if e.layer == "0" && depth > 0 { ctx.layer } else { e.layer.as_str() };
    let layer = drw.layers.get(layer_name);
    if layer.is_some_and(|l| !l.visible || l.frozen) {
        return;
    }
    let index = match e.color {
        256 => layer.map_or(7, |l| l.color),
        0 => ctx.color,
        c => c,
    };
    let rgb = color::rgb(index);
    let mut push = |pts: Vec<DVec2>| {
        if pts.len() > 1 {
            out.push(Stroke { points: pts.into_iter().map(|p| ctx.transform.transform_point2(p)).collect(), rgb });
        }
    };
    match &e.kind {
        EntityKind::Line(l) => push(vec![l.start.truncate(), l.end.truncate()]),
        EntityKind::Ray(r) => {
            let d = (r.through - r.base).truncate().normalize_or(DVec2::X);
            push(vec![r.base.truncate(), r.base.truncate() + d * 1e6]);
        }
        EntityKind::Circle(c) => push(arc_points(c.center.truncate(), c.radius, 0.0, TAU)),
        EntityKind::Arc(a) => push(arc(a)),
        EntityKind::Ellipse(el) => {
            let major = el.major_axis.truncate();
            let minor = DVec2::new(-major.y, major.x) * el.ratio;
            let (s, mut end) = (el.start_param, el.end_param);
            while end <= s {
                end += TAU;
            }
            let n = ((end - s) / STEP).ceil().max(4.0) as usize;
            push((0..=n).map(|i| {
                let t = s + (end - s) * i as f64 / n as f64;
                el.center.truncate() + major * t.cos() + minor * t.sin()
            }).collect());
        }
        EntityKind::LwPolyline(p) => push(bulged(&p.vertices, p.closed)),
        EntityKind::Polyline(p) => {
            if p.flags & (16 | 64) != 0 {
                // meshes: their vertex positions as a wire, face records aside (drawn as faces later)
                let pts: Vec<DVec2> = p.vertices.iter().filter(|v| v.flags & 64 == 0 || v.flags & 128 == 0).map(|v| v.at.truncate()).collect();
                push(pts);
            } else {
                let verts: Vec<LwVertex> = p.vertices.iter().map(|v| LwVertex { at: v.at.truncate(), bulge: v.bulge, ..Default::default() }).collect();
                push(bulged(&verts, p.closed()));
            }
        }
        EntityKind::Spline(sp) => push(spline_points(sp)),
        EntityKind::Solid(s) => {
            // DXF order: the 3rd and 4th corners cross over
            let c = s.corners.map(|p| p.truncate());
            push(vec![c[0], c[1], c[3], c[2], c[0]]);
        }
        EntityKind::Face3d(f) => {
            let c = f.corners.map(|p| p.truncate());
            push(vec![c[0], c[1], c[2], c[3], c[0]]);
        }
        EntityKind::Hatch(h) => {
            for l in &h.loops {
                for edge in &l.edges {
                    push(hatch_edge(edge));
                }
            }
        }
        EntityKind::Leader(l) => push(l.points.iter().map(|p| p.truncate()).collect()),
        EntityKind::MultiLeader(m) => {
            for b in &m.branches {
                for line in &b.lines {
                    let mut pts: Vec<DVec2> = line.iter().map(|p| p.truncate()).collect();
                    pts.push(b.connection.truncate());
                    push(pts);
                }
                push(vec![b.connection.truncate(), b.connection.truncate() + b.dogleg_direction * b.dogleg_length]);
            }
        }
        EntityKind::MLine(m) => {
            for line in mline_lines(drw, m) {
                push(line);
            }
        }
        EntityKind::Image(img) => {
            let (o, u, v) = (img.at.truncate(), img.u.truncate() * img.width_px as f64, img.v.truncate() * img.height_px as f64);
            push(vec![o, o + u, o + u + v, o + v, o]);
        }
        EntityKind::Viewport(v) => {
            if v.id != 1 {
                push(vec![v.min, DVec2::new(v.max.x, v.min.y), v.max, DVec2::new(v.min.x, v.max.y), v.min]);
            }
        }
        EntityKind::Insert(i) | EntityKind::Table(i) => {
            if depth >= MAX_DEPTH {
                return;
            }
            let Some(block) = drw.blocks.get(&i.block) else { return };
            let inner_layer = if e.layer == "0" && depth > 0 { ctx.layer } else { e.layer.as_str() };
            for row in 0..i.rows.max(1) {
                for col in 0..i.columns.max(1) {
                    let offset = DVec2::new(col as f64 * i.column_spacing, row as f64 * i.row_spacing);
                    let local = DAffine2::from_translation(i.at.truncate())
                        * DAffine2::from_angle(i.rotation)
                        * DAffine2::from_translation(offset)
                        * DAffine2::from_scale(i.scale.truncate())
                        * DAffine2::from_translation(-block.base.truncate());
                    let inner = Ctx { transform: ctx.transform * local, color: index, layer: inner_layer };
                    for be in block.entities.values() {
                        entity(drw, be, &inner, depth + 1, out);
                    }
                }
            }
        }
        EntityKind::Dimension(d) => {
            // its block is already in world coordinates
            if let Some(block) = drw.blocks.get(&d.block) {
                let inner = Ctx { transform: ctx.transform, color: index, layer: layer_name };
                for be in block.entities.values() {
                    if depth < MAX_DEPTH {
                        entity(drw, be, &inner, depth + 1, out);
                    }
                }
            }
        }
        EntityKind::Point(_) | EntityKind::MText(_) | EntityKind::Attdef(_) | EntityKind::Attrib(_) => {}
    }
}

fn arc(a: &Arc) -> Vec<DVec2> {
    let mut end = a.end_angle;
    while end <= a.start_angle {
        end += TAU;
    }
    arc_points(a.center.truncate(), a.radius, a.start_angle, end)
}

/// Counterclockwise from `start` to `end` (radians, end > start).
fn arc_points(center: DVec2, radius: f64, start: f64, end: f64) -> Vec<DVec2> {
    let n = ((end - start) / STEP).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let t = start + (end - start) * i as f64 / n as f64;
            center + DVec2::new(t.cos(), t.sin()) * radius
        })
        .collect()
}

/// A polyline with bulges: each bulge is tan(¼ of the arc's angle) from that vertex to the next.
pub fn bulged(vertices: &[LwVertex], closed: bool) -> Vec<DVec2> {
    let n = vertices.len();
    let mut pts = Vec::with_capacity(n + 1);
    let segments = if closed { n } else { n.saturating_sub(1) };
    if let Some(v) = vertices.first() {
        pts.push(v.at);
    }
    for i in 0..segments {
        let (a, b) = (vertices[i], vertices[(i + 1) % n]);
        if a.bulge != 0.0 {
            let (p, q) = (a.at, b.at);
            // the arc's angle, signed (counterclockwise positive), and the center on the chord's left normal
            let sweep = 4.0 * a.bulge.atan();
            let chord = q - p;
            let len = chord.length();
            if len > 0.0 {
                let radius = len / (2.0 * (sweep / 2.0).sin().abs());
                let normal = DVec2::new(-chord.y, chord.x) / len;
                let center = (p + q) / 2.0 + normal * (len / 2.0) / (sweep / 2.0).tan();
                let start = (p - center).y.atan2((p - center).x);
                let steps = (sweep.abs() / STEP).ceil().max(2.0) as usize;
                for s in 1..steps {
                    let t = start + sweep * s as f64 / steps as f64;
                    pts.push(center + DVec2::new(t.cos(), t.sin()) * radius);
                }
            }
        }
        pts.push(b.at);
    }
    pts
}

/// A NURBS curve by de Boor's algorithm, 16 points a knot span.
pub fn spline_points(sp: &Spline) -> Vec<DVec2> {
    let p = sp.degree.max(1) as usize;
    let cps: Vec<DVec2> = sp.control_points.iter().map(|c| c.truncate()).collect();
    let n = cps.len();
    let knots = &sp.knots;
    if n <= p || knots.len() != n + p + 1 {
        // no valid curve: the control polygon (or the fit points)
        return if n > 1 { cps } else { sp.fit_points.iter().map(|c| c.truncate()).collect() };
    }
    let weights: Vec<f64> = if sp.weights.len() == n { sp.weights.clone() } else { vec![1.0; n] };
    let (t0, t1) = (knots[p], knots[n]);
    if t1 <= t0 {
        return cps;
    }
    let samples = (n - p) * 16;
    let mut pts = Vec::with_capacity(samples + 1);
    for s in 0..=samples {
        let t = t0 + (t1 - t0) * s as f64 / samples as f64;
        // the span: knots[k] <= t < knots[k + 1], p <= k < n
        let mut k = p;
        while k + 1 < n && knots[k + 1] <= t {
            k += 1;
        }
        // homogeneous de Boor
        let mut d: Vec<(DVec2, f64)> = (0..=p).map(|j| (cps[j + k - p] * weights[j + k - p], weights[j + k - p])).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = j + k - p;
                let denom = knots[i + p + 1 - r] - knots[i];
                let alpha = if denom == 0.0 { 0.0 } else { (t - knots[i]) / denom };
                d[j] = (d[j - 1].0 * (1.0 - alpha) + d[j].0 * alpha, d[j - 1].1 * (1.0 - alpha) + d[j].1 * alpha);
            }
        }
        let (q, w) = d[p];
        pts.push(if w != 0.0 { q / w } else { q });
    }
    pts
}

fn hatch_edge(edge: &HatchEdge) -> Vec<DVec2> {
    match edge {
        HatchEdge::Line { start, end } => vec![*start, *end],
        HatchEdge::Polyline { vertices, closed } => bulged(vertices, *closed),
        HatchEdge::Arc { center, radius, start_angle, end_angle, ccw } => {
            // a clockwise edge has its angles mirrored: its counterclockwise range is −end..−start
            let (s, e) = if *ccw { (*start_angle, *end_angle) } else { (-*end_angle, -*start_angle) };
            let mut e = e;
            while e <= s {
                e += TAU;
            }
            arc_points(*center, *radius, s, e)
        }
        HatchEdge::Ellipse { center, major_axis, ratio, start_angle, end_angle, ccw } => {
            let (s, e) = if *ccw { (*start_angle, *end_angle) } else { (-*end_angle, -*start_angle) };
            let mut e = e;
            while e <= s {
                e += TAU;
            }
            let minor = DVec2::new(-major_axis.y, major_axis.x) * *ratio;
            let n = ((e - s) / STEP).ceil().max(4.0) as usize;
            (0..=n)
                .map(|i| {
                    let t = s + (e - s) * i as f64 / n as f64;
                    *center + *major_axis * t.cos() + minor * t.sin()
                })
                .collect()
        }
        HatchEdge::Spline(sp) => spline_points(sp),
    }
}

/// Each element of an MLINE: through every vertex, along its miter by the element's first parameter.
fn mline_lines(drw: &Drawing, m: &MLine) -> Vec<Vec<DVec2>> {
    let elements = m.vertices.first().map_or(0, |v| v.element_params.len());
    let closed = m.flags & 2 != 0;
    let mut out = Vec::new();
    if elements > 0 {
        for k in 0..elements {
            let mut pts: Vec<DVec2> = m
                .vertices
                .iter()
                .map(|v| v.at.truncate() + v.miter.truncate() * v.element_params.get(k).and_then(|p| p.first()).copied().unwrap_or(0.0))
                .collect();
            if closed && pts.len() > 1 {
                pts.push(pts[0]);
            }
            out.push(pts);
        }
    } else {
        // read from a .gcd: no parameters, the style's offsets along the segments' normals
        let offsets: Vec<f64> = drw.mline_styles.get(&m.style).map_or(vec![0.5, -0.5], |s| s.elements.iter().map(|e| e.offset).collect());
        let pts: Vec<DVec2> = m.vertices.iter().map(|v| v.at.truncate()).collect();
        for o in offsets {
            let line: Vec<DVec2> = (0..pts.len())
                .map(|i| {
                    let d = if i + 1 < pts.len() { pts[i + 1] - pts[i] } else { pts[i] - pts[i.saturating_sub(1)] };
                    let n = DVec2::new(-d.y, d.x).normalize_or(DVec2::Y);
                    pts[i] + n * o * m.scale
                })
                .collect();
            out.push(line);
        }
    }
    out
}

/// The box around strokes: (min, max), or None when there is nothing.
pub fn bounds(strokes: &[Stroke]) -> Option<(DVec2, DVec2)> {
    let mut it = strokes.iter().flat_map(|s| s.points.iter()).filter(|p| p.is_finite() && p.abs().max_element() < 1e9);
    let first = *it.next()?;
    Some(it.fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_circle_bulge() {
        let v = [LwVertex { at: DVec2::ZERO, bulge: 1.0, ..Default::default() }, LwVertex { at: DVec2::new(2.0, 0.0), ..Default::default() }];
        let pts = bulged(&v, false);
        // counterclockwise from (0,0) to (2,0): through (1,-1)
        let lowest = pts.iter().map(|p| p.y).fold(f64::MAX, f64::min);
        assert!((lowest + 1.0).abs() < 1e-3, "{lowest}");
        assert!(pts.iter().all(|p| (p.distance(DVec2::new(1.0, 0.0)) - 1.0).abs() < 1e-9));
    }

    #[test]
    fn a_clamped_spline_starts_and_ends_on_its_control_points() {
        let sp = Spline {
            degree: 2,
            flags: 0,
            knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            knot_tolerance: 0.0,
            control_points: vec![glam::DVec3::ZERO, glam::DVec3::new(1.0, 1.0, 0.0), glam::DVec3::new(2.0, 0.0, 0.0)],
            control_tolerance: 0.0,
            weights: vec![],
            fit_points: vec![],
            fit_tolerance: 0.0,
            start_tangent: None,
            end_tangent: None,
        };
        let pts = spline_points(&sp);
        assert_eq!(pts.first().copied(), Some(DVec2::ZERO));
        assert!(pts.last().unwrap().distance(DVec2::new(2.0, 0.0)) < 1e-12);
        // the middle of a quadratic Bézier: (1, 0.5)
        assert!(pts[pts.len() / 2].distance(DVec2::new(1.0, 0.5)) < 1e-12);
    }
}
