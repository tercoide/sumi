//! Grips (Gambas' `GripPoints` / `GripEdit` of each entity class): the points a selected entity shows, and what
//! moving one of them does. Moving a "middle" grip (a line's, a circle's center, a block's insertion point) moves
//! the whole entity; the others reshape it.

use std::f64::consts::FRAC_PI_2;

use glam::{DVec2, DVec3};

use crate::transform::{transform, Similarity};
use crate::{Entity, EntityKind};

fn ang(v: DVec2) -> f64 {
    v.y.atan2(v.x).rem_euclid(std::f64::consts::TAU)
}

/// The grips of an entity, in world coordinates (none for what can't be edited by grips yet).
pub fn grips(e: &Entity) -> Vec<DVec2> {
    let mut e = e.clone();
    e.to_world();
    let p = |v: DVec3| v.truncate();
    match &e.kind {
        EntityKind::Line(l) => vec![p(l.start), (p(l.start) + p(l.end)) / 2.0, p(l.end)],
        EntityKind::Ray(r) => vec![p(r.base), p(r.through)],
        EntityKind::Point(pt) => vec![p(pt.at)],
        EntityKind::Circle(c) => {
            let o = p(c.center);
            let mut g = vec![o];
            g.extend((0..4).map(|k| o + DVec2::from_angle(k as f64 * FRAC_PI_2) * c.radius));
            g
        }
        EntityKind::Arc(a) => {
            let o = p(a.center);
            let mut end = a.end_angle;
            while end <= a.start_angle {
                end += std::f64::consts::TAU;
            }
            let at = |t: f64| o + DVec2::from_angle(t) * a.radius;
            vec![o, at(a.start_angle), at((a.start_angle + end) / 2.0), at(end)]
        }
        EntityKind::Ellipse(el) => {
            let (o, m) = (p(el.center), p(el.major_axis));
            let minor = DVec2::new(-m.y, m.x) * el.ratio;
            vec![o, o + m, o - m, o + minor, o - minor]
        }
        EntityKind::LwPolyline(l) => l.vertices.iter().map(|v| v.at).collect(),
        EntityKind::Polyline(l) => l.vertices.iter().map(|v| p(v.at)).collect(),
        EntityKind::Spline(s) => s.control_points.iter().map(|c| p(*c)).collect(),
        EntityKind::Solid(s) => s.corners.iter().map(|c| p(*c)).collect(),
        EntityKind::Face3d(f) => f.corners.iter().map(|c| p(*c)).collect(),
        EntityKind::MText(m) => vec![p(m.at)],
        EntityKind::Attdef(a) | EntityKind::Attrib(a) => vec![p(a.at)],
        EntityKind::Insert(i) | EntityKind::Table(i) => vec![p(i.at)],
        EntityKind::MLine(m) => m.vertices.iter().map(|v| p(v.at)).collect(),
        _ => vec![],
    }
}

/// The entity with grip `k` moved to `to`; None when that would make it degenerate (a zero radius...).
pub fn move_grip(e: &Entity, k: usize, to: DVec2) -> Option<Entity> {
    let from = *grips(e).get(k)?;
    let mut out = e.clone();
    out.to_world();
    // the grips that move the whole entity: a line's middle, centers, insertion points
    let whole = match &out.kind {
        EntityKind::Line(_) => k == 1,
        EntityKind::Circle(_) | EntityKind::Arc(_) | EntityKind::Ellipse(_) => k == 0,
        EntityKind::Point(_) | EntityKind::MText(_) | EntityKind::Attdef(_) | EntityKind::Attrib(_) | EntityKind::Insert(_) | EntityKind::Table(_) => true,
        _ => false,
    };
    if whole {
        transform(&mut out, &Similarity::translation(to - from));
        return Some(out);
    }
    match &mut out.kind {
        EntityKind::Line(l) => {
            if k == 0 {
                l.start = to.extend(l.start.z);
            } else {
                l.end = to.extend(l.end.z);
            }
        }
        EntityKind::Ray(r) => {
            if k == 0 {
                r.base = to.extend(r.base.z);
            } else {
                r.through = to.extend(r.through.z);
            }
        }
        EntityKind::Circle(c) => c.radius = c.center.truncate().distance(to),
        EntityKind::Arc(a) => {
            let o = a.center.truncate();
            match k {
                1 => a.start_angle = ang(to - o),
                2 => a.radius = o.distance(to),
                _ => a.end_angle = ang(to - o),
            }
        }
        EntityKind::Ellipse(el) => {
            let o = el.center.truncate();
            match k {
                1 | 2 => {
                    // the major axis turns and stretches; the minor keeps its length
                    let minor = el.major_axis.truncate().length() * el.ratio;
                    let m = if k == 1 { to - o } else { o - to };
                    if m.length() == 0.0 {
                        return None;
                    }
                    el.major_axis = m.extend(0.0);
                    el.ratio = minor / m.length();
                }
                _ => {
                    // the minor axis: its distance to the major axis line
                    let m = el.major_axis.truncate();
                    let n = DVec2::new(-m.y, m.x).normalize_or_zero();
                    el.ratio = (to - o).dot(n).abs() / m.length();
                }
            }
            if !(el.ratio > 0.0 && el.ratio <= 1.0) {
                return None;
            }
        }
        EntityKind::LwPolyline(l) => l.vertices.get_mut(k)?.at = to,
        EntityKind::Polyline(l) => {
            let v = l.vertices.get_mut(k)?;
            v.at = to.extend(v.at.z);
        }
        EntityKind::Spline(s) => {
            // a control point moved: the fit points no longer describe the curve (AutoCAD drops them too)
            let c = s.control_points.get_mut(k)?;
            *c = to.extend(c.z);
            s.fit_points.clear();
            s.start_tangent = None;
            s.end_tangent = None;
        }
        EntityKind::Solid(crate::entity::Solid { corners }) | EntityKind::Face3d(crate::entity::Face3d { corners, .. }) => {
            let c = corners.get_mut(k)?;
            *c = to.extend(c.z);
        }
        EntityKind::MLine(m) => {
            let v = m.vertices.get_mut(k)?;
            v.at = to.extend(v.at.z);
        }
        _ => return None,
    }
    let ok = match &out.kind {
        EntityKind::Line(l) => l.start != l.end,
        EntityKind::Circle(c) => c.radius > 0.0,
        EntityKind::Arc(a) => a.radius > 0.0,
        _ => true,
    };
    ok.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Circle, Line};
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

    #[test]
    fn line_end_and_middle_grips() {
        let e = ent(EntityKind::Line(Line { start: DVec3::ZERO, end: DVec3::new(2.0, 0.0, 0.0) }));
        assert_eq!(grips(&e).len(), 3);
        let moved = move_grip(&e, 2, DVec2::new(2.0, 2.0)).unwrap();
        let EntityKind::Line(l) = &moved.kind else { panic!() };
        assert_eq!(l.end, DVec3::new(2.0, 2.0, 0.0));
        // the middle moves it all
        let moved = move_grip(&e, 1, DVec2::new(1.0, 1.0)).unwrap();
        let EntityKind::Line(l) = &moved.kind else { panic!() };
        assert_eq!((l.start, l.end), (DVec3::new(0.0, 1.0, 0.0), DVec3::new(2.0, 1.0, 0.0)));
        // onto the other end: refused
        assert!(move_grip(&e, 2, DVec2::ZERO).is_none());
    }

    #[test]
    fn circle_quadrant_sets_the_radius() {
        let e = ent(EntityKind::Circle(Circle { center: DVec3::ZERO, radius: 1.0 }));
        let moved = move_grip(&e, 2, DVec2::new(0.0, 3.0)).unwrap();
        let EntityKind::Circle(c) = &moved.kind else { panic!() };
        assert_eq!(c.radius, 3.0);
        assert!(move_grip(&e, 1, DVec2::ZERO).is_none());
    }
}
