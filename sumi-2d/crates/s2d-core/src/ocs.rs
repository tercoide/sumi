//! Entities drawn from below: extrusion (0, 0, −1). GambasCAD is 2D, so on reading they are turned into the
//! same entity seen from above (extrusion +Z), as Gambas' `DeExtrude` does.
//!
//! The DXF keeps some genders in their own coordinate system (OCS: CIRCLE, ARC, LWPOLYLINE, 2D POLYLINE, SOLID,
//! INSERT, TEXT / ATTRIB / ATTDEF, HATCH); for a −Z extrusion that system has X reversed (the arbitrary axis
//! algorithm gives OCS (x, y, z) = WCS (−x, y, −z)), so they are mirrored in X. The others (LINE, POINT, 3DFACE,
//! ELLIPSE, SPLINE, MTEXT, LEADER, MLINE…) already have their points in world coordinates: they stay where they
//! are, and an ELLIPSE only runs the other way. Gambas mirrored every gender, which moved those to the wrong
//! side.
//!
//! Texts keep their rotation, as Gambas keeps them readable instead of mirroring the letters.

use std::f64::consts::PI;

use glam::{DVec2, DVec3};

use crate::entity::{HatchEdge, Spline};
use crate::{Entity, EntityKind};

impl Entity {
    /// True for an extrusion of (0, 0, −1).
    pub fn seen_from_below(&self) -> bool {
        self.extrusion.x.abs() < 1e-12 && self.extrusion.y.abs() < 1e-12 && self.extrusion.z < 0.0
    }

    /// Turns an entity seen from below into the same one seen from above; others are left as they are.
    pub fn to_world(&mut self) {
        if !self.seen_from_below() {
            return;
        }
        let m = |p: &mut DVec3| p.x = -p.x;
        let m2 = |p: &mut DVec2| p.x = -p.x;
        match &mut self.kind {
            EntityKind::Circle(c) => m(&mut c.center),
            EntityKind::Arc(a) => {
                m(&mut a.center);
                (a.start_angle, a.end_angle) = (PI - a.end_angle, PI - a.start_angle);
            }
            EntityKind::LwPolyline(p) => {
                for v in &mut p.vertices {
                    m2(&mut v.at);
                    v.bulge = -v.bulge;
                }
            }
            // a 3D polyline or a mesh is in world coordinates
            EntityKind::Polyline(p) if p.flags & (8 | 16 | 64) == 0 => {
                for v in &mut p.vertices {
                    m(&mut v.at);
                    v.bulge = -v.bulge;
                }
            }
            EntityKind::Solid(s) => s.corners.iter_mut().for_each(m),
            EntityKind::Insert(i) | EntityKind::Table(i) => {
                m(&mut i.at);
                i.scale.x = -i.scale.x;
                i.rotation = -i.rotation;
                for a in &mut i.attribs {
                    a.to_world();
                }
            }
            EntityKind::Attdef(a) | EntityKind::Attrib(a) => {
                m(&mut a.at);
                if let Some(p) = a.align_at.as_mut() {
                    m(p);
                }
            }
            EntityKind::Hatch(h) => {
                for l in &mut h.loops {
                    for e in &mut l.edges {
                        mirror_edge(e);
                    }
                }
                h.seed_points.iter_mut().for_each(m2);
                // a solid fill has no pattern to turn
                if !h.solid {
                    h.angle = PI - h.angle;
                }
                for p in &mut h.pattern_lines {
                    p.angle = PI - p.angle;
                    m2(&mut p.base);
                    m2(&mut p.offset);
                }
            }
            EntityKind::Ellipse(e) => (e.start_param, e.end_param) = (-e.end_param, -e.start_param),
            // world coordinates already (a DXF TEXT read as MTEXT was mirrored by the reader)
            _ => {}
        }
        self.extrusion = DVec3::Z;
    }
}

/// A hatch edge in the mirrored OCS. Clockwise arcs and ellipses are first written counterclockwise (their file
/// angles are mirrored: the counterclockwise range is −end..−start), then mirrored.
fn mirror_edge(e: &mut HatchEdge) {
    match e {
        HatchEdge::Line { start, end } => {
            start.x = -start.x;
            end.x = -end.x;
        }
        HatchEdge::Arc { center, start_angle, end_angle, ccw, .. } => {
            if !*ccw {
                (*start_angle, *end_angle) = (-*end_angle, -*start_angle);
                *ccw = true;
            }
            center.x = -center.x;
            (*start_angle, *end_angle) = (PI - *end_angle, PI - *start_angle);
        }
        HatchEdge::Ellipse { center, major_axis, start_angle, end_angle, ccw, .. } => {
            if !*ccw {
                (*start_angle, *end_angle) = (-*end_angle, -*start_angle);
                *ccw = true;
            }
            center.x = -center.x;
            major_axis.x = -major_axis.x;
            (*start_angle, *end_angle) = (-*end_angle, -*start_angle);
        }
        HatchEdge::Polyline { vertices, .. } => {
            for v in vertices {
                v.at.x = -v.at.x;
                v.bulge = -v.bulge;
            }
        }
        HatchEdge::Spline(sp) => mirror_spline(sp),
    }
}

fn mirror_spline(sp: &mut Spline) {
    let m = |p: &mut DVec3| p.x = -p.x;
    sp.control_points.iter_mut().for_each(m);
    sp.fit_points.iter_mut().for_each(m);
    if let Some(t) = sp.start_tangent.as_mut() {
        m(t);
    }
    if let Some(t) = sp.end_tangent.as_mut() {
        m(t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Arc, Ellipse};
    use crate::Handle;

    fn entity(kind: EntityKind) -> Entity {
        Entity {
            handle: Handle(1),
            layer: "0".into(),
            color: 256,
            line_width: -1,
            line_type: String::new(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::NEG_Z,
            kind,
        }
    }

    #[test]
    fn arcs_mirror_and_ellipses_only_turn() {
        let mut a = entity(EntityKind::Arc(Arc { center: DVec3::new(5.0, 1.0, 0.0), radius: 1.0, start_angle: 0.0, end_angle: PI / 2.0 }));
        a.to_world();
        let EntityKind::Arc(arc) = &a.kind else { panic!() };
        assert_eq!(arc.center.x, -5.0);
        assert!((arc.start_angle - PI / 2.0).abs() < 1e-12 && (arc.end_angle - PI).abs() < 1e-12);
        assert_eq!(a.extrusion, DVec3::Z);
        let mut e = entity(EntityKind::Ellipse(Ellipse {
            center: DVec3::new(5.0, 0.0, 0.0),
            major_axis: DVec3::X,
            ratio: 0.5,
            start_param: PI,
            end_param: 1.5 * PI,
        }));
        e.to_world();
        let EntityKind::Ellipse(el) = &e.kind else { panic!() };
        assert_eq!(el.center.x, 5.0, "an ellipse's points are in world coordinates already");
        assert_eq!((el.start_param, el.end_param), (-1.5 * PI, -PI));
    }
}
