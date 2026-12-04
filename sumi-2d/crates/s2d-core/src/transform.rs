//! Moving, turning, scaling and mirroring entities (Gambas' `Translate`, `Rotate`, `Scale`, `Mirror` of each
//! entity class): one similarity applied to every gender's points, vectors, sizes and angles.
//!
//! Arcs stay counterclockwise (a mirror swaps their ends), texts stay readable after a mirror (AutoCAD's
//! MIRRTEXT 0: the text moves, its letters don't turn over), blocks inserted mirrored get a negative Y scale.
//! Entities seen from below are turned to be seen from above first.

use std::f64::consts::{PI, TAU};

use glam::{DAffine2, DVec2, DVec3};

use crate::entity::{HatchEdge, LwVertex, Spline};
use crate::{Entity, EntityKind};

/// A similarity of the plane: `p' = m p`, with m a turn, a uniform scale, an optional mirror and a move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similarity {
    pub m: DAffine2,
}

impl Similarity {
    pub fn translation(d: DVec2) -> Similarity {
        Similarity { m: DAffine2::from_translation(d) }
    }

    /// Turns `angle` radians counterclockwise about `base`.
    pub fn rotation(base: DVec2, angle: f64) -> Similarity {
        Similarity { m: DAffine2::from_translation(base) * DAffine2::from_angle(angle) * DAffine2::from_translation(-base) }
    }

    pub fn scaling(base: DVec2, factor: f64) -> Similarity {
        Similarity { m: DAffine2::from_translation(base) * DAffine2::from_scale(DVec2::splat(factor)) * DAffine2::from_translation(-base) }
    }

    /// Mirrors about the line through `a` with direction `angle`.
    pub fn mirror(a: DVec2, angle: f64) -> Similarity {
        let (s, c) = (2.0 * angle).sin_cos();
        let reflect = DAffine2::from_cols_array(&[c, s, s, -c, 0.0, 0.0]);
        Similarity { m: DAffine2::from_translation(a) * reflect * DAffine2::from_translation(-a) }
    }

    /// The scale factor.
    pub fn factor(&self) -> f64 {
        self.m.matrix2.determinant().abs().sqrt()
    }

    pub fn mirrors(&self) -> bool {
        self.m.matrix2.determinant() < 0.0
    }

    pub fn point(&self, p: DVec3) -> DVec3 {
        self.m.transform_point2(p.truncate()).extend(p.z)
    }

    pub fn point2(&self, p: DVec2) -> DVec2 {
        self.m.transform_point2(p)
    }

    pub fn vector(&self, v: DVec3) -> DVec3 {
        self.m.transform_vector2(v.truncate()).extend(v.z)
    }

    pub fn vector2(&self, v: DVec2) -> DVec2 {
        self.m.transform_vector2(v)
    }

    /// Where a direction (radians) goes.
    pub fn angle(&self, a: f64) -> f64 {
        let d = self.m.transform_vector2(DVec2::new(a.cos(), a.sin()));
        d.y.atan2(d.x)
    }

    /// A text's direction after the change: as `angle` without a mirror; with one, the mirrored direction or its
    /// opposite, the one nearer the text's own (so that it still reads from left to right).
    pub fn text_angle(&self, a: f64) -> f64 {
        let t = self.angle(a);
        if !self.mirrors() {
            return t;
        }
        let near = |x: f64| ((x - a + PI).rem_euclid(TAU) - PI).abs();
        let flipped = t + PI;
        if near(flipped) < near(t) - 1e-9 { flipped } else { t }
    }

    /// An arc's ends after the change, still counterclockwise.
    pub fn arc(&self, start: f64, end: f64) -> (f64, f64) {
        if self.mirrors() { (self.angle(end), self.angle(start)) } else { (self.angle(start), self.angle(end)) }
    }
}

fn norm(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

fn vertices(vs: &mut [LwVertex], t: &Similarity) {
    let s = t.factor();
    for v in vs {
        v.at = t.point2(v.at);
        v.start_width *= s;
        v.end_width *= s;
        if t.mirrors() {
            v.bulge = -v.bulge;
        }
    }
}

fn spline(sp: &mut Spline, t: &Similarity) {
    for p in sp.control_points.iter_mut().chain(sp.fit_points.iter_mut()) {
        *p = t.point(*p);
    }
    for v in [&mut sp.start_tangent, &mut sp.end_tangent].into_iter().flatten() {
        *v = t.vector(*v);
    }
}

/// Applies `t` to an entity (its attributes too). A dimension's block is the drawing's: `Drawing::transform` moves it.
pub fn transform(e: &mut Entity, t: &Similarity) {
    e.to_world();
    let s = t.factor();
    match &mut e.kind {
        EntityKind::Line(l) => {
            l.start = t.point(l.start);
            l.end = t.point(l.end);
        }
        EntityKind::Ray(r) => {
            r.base = t.point(r.base);
            r.through = t.point(r.through);
        }
        EntityKind::Point(p) => p.at = t.point(p.at),
        EntityKind::Circle(c) => {
            c.center = t.point(c.center);
            c.radius *= s;
        }
        EntityKind::Arc(a) => {
            a.center = t.point(a.center);
            a.radius *= s;
            let (start, end) = t.arc(a.start_angle, a.end_angle);
            (a.start_angle, a.end_angle) = (norm(start), norm(end));
        }
        EntityKind::Ellipse(el) => {
            el.center = t.point(el.center);
            el.major_axis = t.vector(el.major_axis);
            if t.mirrors() {
                // the minor axis turns over: parameter t becomes −t, the ends swap
                let (a, b) = (el.start_param, el.end_param);
                let whole = (b - a - TAU).abs() < 1e-9 || (a == 0.0 && b == 0.0);
                if !whole {
                    (el.start_param, el.end_param) = (norm(-b), norm(-a));
                }
            }
        }
        EntityKind::LwPolyline(p) => {
            vertices(&mut p.vertices, t);
            p.constant_width *= s;
        }
        EntityKind::Polyline(p) => {
            for v in &mut p.vertices {
                v.at = t.point(v.at);
                v.start_width *= s;
                v.end_width *= s;
                if t.mirrors() {
                    v.bulge = -v.bulge;
                }
            }
        }
        EntityKind::Spline(sp) => spline(sp, t),
        EntityKind::Solid(so) => so.corners = so.corners.map(|c| t.point(c)),
        EntityKind::Face3d(f) => f.corners = f.corners.map(|c| t.point(c)),
        EntityKind::MText(m) => {
            m.at = t.point(m.at);
            m.content.height *= s;
            m.content.rotation = t.text_angle(m.content.rotation);
            match &mut m.content.frame {
                crate::text::TextFrame::Box { width } => *width *= s,
                crate::text::TextFrame::Fit { end } | crate::text::TextFrame::Aligned { end } => *end = t.point(*end),
                crate::text::TextFrame::Free => {}
            }
        }
        EntityKind::Attdef(a) | EntityKind::Attrib(a) => {
            a.at = t.point(a.at);
            a.align_at = a.align_at.map(|p| t.point(p));
            a.height *= s;
            a.rotation = t.text_angle(a.rotation);
        }
        EntityKind::Insert(i) | EntityKind::Table(i) => {
            i.at = t.point(i.at);
            i.rotation = t.angle(i.rotation);
            i.scale.x *= s;
            i.scale.y *= if t.mirrors() { -s } else { s };
            i.scale.z *= s;
            i.column_spacing *= s;
            i.row_spacing *= s;
            for a in &mut i.attribs {
                transform(a, t);
            }
        }
        EntityKind::Dimension(d) => {
            // point 12 (index 2) is AutoCAD's clone insertion point, unused
            for (k, p) in d.points.iter_mut().enumerate() {
                if k != 2 {
                    *p = t.point(*p);
                }
            }
            d.rotation = t.angle(d.rotation);
            d.horizontal_direction = t.angle(d.horizontal_direction);
            d.measure *= s;
            d.leader_length *= s;
        }
        EntityKind::Leader(l) => {
            for p in &mut l.points {
                *p = t.point(*p);
            }
            l.text_height *= s;
            l.text_width *= s;
        }
        EntityKind::MultiLeader(m) => {
            m.text_at = t.point(m.text_at);
            m.text_height *= s;
            m.text_direction = t.vector2(m.text_direction);
            m.arrow_size *= s;
            m.landing_gap *= s;
            m.dogleg_length *= s;
            for b in &mut m.branches {
                b.connection = t.point(b.connection);
                b.dogleg_direction = t.vector2(b.dogleg_direction).normalize_or_zero();
                b.dogleg_length *= s;
                for l in &mut b.lines {
                    for p in l.iter_mut() {
                        *p = t.point(*p);
                    }
                }
            }
        }
        EntityKind::Hatch(h) => {
            h.angle = norm(t.angle(h.angle));
            h.scale *= s;
            for l in &mut h.loops {
                for edge in &mut l.edges {
                    match edge {
                        HatchEdge::Polyline { vertices: vs, .. } => vertices(vs, t),
                        HatchEdge::Line { start, end } => {
                            *start = t.point2(*start);
                            *end = t.point2(*end);
                        }
                        HatchEdge::Arc { center, radius, start_angle, end_angle, ccw } => {
                            // the angles of a clockwise edge are measured clockwise (DXF): turn them to directions
                            let dir = |a: f64, ccw: bool| if ccw { a } else { -a };
                            let (a0, a1) = (t.angle(dir(*start_angle, *ccw)), t.angle(dir(*end_angle, *ccw)));
                            let now_ccw = *ccw != t.mirrors();
                            *center = t.point2(*center);
                            *radius *= s;
                            *start_angle = norm(dir(a0, now_ccw));
                            *end_angle = norm(dir(a1, now_ccw));
                            *ccw = now_ccw;
                        }
                        HatchEdge::Ellipse { center, major_axis, ccw, .. } => {
                            // parameter t becomes −t in the mirrored frame: the same values, the other way round
                            *center = t.point2(*center);
                            *major_axis = t.vector2(*major_axis);
                            if t.mirrors() {
                                *ccw = !*ccw;
                            }
                        }
                        HatchEdge::Spline(sp) => spline(sp, t),
                    }
                }
            }
            for f in &mut h.pattern_lines {
                f.angle = norm(t.angle(f.angle));
                f.base = t.point2(f.base);
                f.offset = t.vector2(f.offset);
                for d in &mut f.dashes {
                    *d *= s;
                }
            }
            for p in &mut h.seed_points {
                *p = t.point2(*p);
            }
        }
        EntityKind::MLine(m) => {
            m.scale *= s;
            for v in &mut m.vertices {
                v.at = t.point(v.at);
                v.direction = t.vector(v.direction).normalize_or_zero();
                v.miter = t.vector(v.miter).normalize_or_zero();
                for p in v.element_params.iter_mut().chain(v.fill_params.iter_mut()).flatten() {
                    *p *= s;
                }
            }
        }
        EntityKind::Image(i) => {
            i.at = t.point(i.at);
            i.u = t.vector(i.u);
            i.v = t.vector(i.v);
        }
        EntityKind::Viewport(v) => {
            // a viewport stays upright: its center moves and its size scales; it keeps showing the same Model
            let c = (v.min + v.max) / 2.0;
            let half = (v.max - v.min) / 2.0 * s;
            let model_center = (c - v.pan) / v.scale;
            let nc = t.point2(c);
            v.min = nc - half;
            v.max = nc + half;
            v.scale *= s;
            v.pan = nc - model_center * v.scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Arc, Circle, Line};
    use crate::Handle;

    fn ent(kind: EntityKind) -> Entity {
        Entity {
            handle: Handle(1),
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

    fn close(a: DVec3, b: DVec3) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn rotation_scale_and_move_of_a_line() {
        let mut e = ent(EntityKind::Line(Line { start: DVec3::new(1.0, 0.0, 0.0), end: DVec3::new(2.0, 0.0, 0.0) }));
        transform(&mut e, &Similarity::rotation(DVec2::ZERO, PI / 2.0));
        transform(&mut e, &Similarity::scaling(DVec2::ZERO, 2.0));
        transform(&mut e, &Similarity::translation(DVec2::new(1.0, 1.0)));
        let EntityKind::Line(l) = &e.kind else { panic!() };
        assert!(close(l.start, DVec3::new(1.0, 3.0, 0.0)) && close(l.end, DVec3::new(1.0, 5.0, 0.0)), "{l:?}");
    }

    #[test]
    fn a_mirrored_arc_stays_counterclockwise() {
        // the upper half of a unit circle, mirrored about the Y axis: still the upper half
        let mut e = ent(EntityKind::Arc(Arc { center: DVec3::new(3.0, 0.0, 0.0), radius: 1.0, start_angle: 0.0, end_angle: PI / 2.0 }));
        transform(&mut e, &Similarity::mirror(DVec2::ZERO, PI / 2.0));
        let EntityKind::Arc(a) = &e.kind else { panic!() };
        assert!(close(a.center, DVec3::new(-3.0, 0.0, 0.0)));
        assert!((a.start_angle - PI / 2.0).abs() < 1e-9 && (a.end_angle - PI).abs() < 1e-9, "{a:?}");
        let mut c = ent(EntityKind::Circle(Circle { center: DVec3::ZERO, radius: 2.0 }));
        transform(&mut c, &Similarity::scaling(DVec2::new(1.0, 0.0), 0.5));
        let EntityKind::Circle(c) = &c.kind else { panic!() };
        assert!(close(c.center, DVec3::new(0.5, 0.0, 0.0)) && (c.radius - 1.0).abs() < 1e-12);
    }

    #[test]
    fn mirrored_text_still_reads_left_to_right() {
        let t = Similarity::mirror(DVec2::ZERO, PI / 2.0);
        assert!(t.text_angle(0.0).rem_euclid(TAU).abs() < 1e-9);
        let t = Similarity::mirror(DVec2::ZERO, 0.0);
        assert!(t.text_angle(0.0).rem_euclid(TAU).abs() < 1e-9);
    }
}
