//! Grips (los `GripPoints` / `GripEdit` de cada clase de entidad de Gambas): los puntos que muestra una entidad
//! seleccionada, y qué hace moverlos. Mover un grip "del medio" (el de una línea, el centro de un círculo, el punto
//! de inserción de un bloque) mueve la entidad entera; los otros la deforman.

use std::f64::consts::FRAC_PI_2;

use glam::{DVec2, DVec3};

use crate::transform::{transform, Similarity};
use crate::{Entity, EntityKind};

// El ángulo de un vector, en 0..2π.
fn ang(v: DVec2) -> f64 {
    v.y.atan2(v.x).rem_euclid(std::f64::consts::TAU)
}

/// Los grips de una entidad, en coordenadas del mundo (ninguno para lo que aún no se edita con grips).
pub fn grips(e: &Entity) -> Vec<DVec2> {
    // se trabaja sobre una copia ya vista desde arriba (sin extrusión negativa)
    let mut e = e.clone();
    e.to_world();
    let p = |v: DVec3| v.truncate();
    match &e.kind {
        // línea: extremo, medio, extremo
        EntityKind::Line(l) => vec![p(l.start), (p(l.start) + p(l.end)) / 2.0, p(l.end)],
        EntityKind::Ray(r) => vec![p(r.base), p(r.through)],
        EntityKind::Point(pt) => vec![p(pt.at)],
        // círculo: el centro y los cuatro cuadrantes
        EntityKind::Circle(c) => {
            let o = p(c.center);
            let mut g = vec![o];
            g.extend((0..4).map(|k| o + DVec2::from_angle(k as f64 * FRAC_PI_2) * c.radius));
            g
        }
        // arco: el centro, el inicio, la mitad y el final
        EntityKind::Arc(a) => {
            let o = p(a.center);
            // el final siempre después del inicio, dando vueltas si hace falta
            let mut end = a.end_angle;
            while end <= a.start_angle {
                end += std::f64::consts::TAU;
            }
            let at = |t: f64| o + DVec2::from_angle(t) * a.radius;
            vec![o, at(a.start_angle), at((a.start_angle + end) / 2.0), at(end)]
        }
        // elipse: el centro, los dos extremos del eje mayor y los dos del menor
        EntityKind::Ellipse(el) => {
            let (o, m) = (p(el.center), p(el.major_axis));
            let minor = DVec2::new(-m.y, m.x) * el.ratio;
            vec![o, o + m, o - m, o + minor, o - minor]
        }
        // polilíneas, splines, sólidos y caras: un grip por vértice o punto de control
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

/// La entidad con el grip `k` movido a `to`; None cuando eso la dejaría degenerada (un radio cero...).
pub fn move_grip(e: &Entity, k: usize, to: DVec2) -> Option<Entity> {
    let from = *grips(e).get(k)?;
    let mut out = e.clone();
    out.to_world();
    // los grips que mueven la entidad entera: el medio de una línea, los centros, los puntos de inserción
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
    // los demás grips deforman la entidad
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
        // el grip de un círculo cambia su radio
        EntityKind::Circle(c) => c.radius = c.center.truncate().distance(to),
        EntityKind::Arc(a) => {
            let o = a.center.truncate();
            // arco: 1 el ángulo inicial, 2 el radio (el del medio), 3 el ángulo final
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
                    // el eje mayor gira y se estira; el menor conserva su largo
                    let minor = el.major_axis.truncate().length() * el.ratio;
                    let m = if k == 1 { to - o } else { o - to };
                    if m.length() == 0.0 {
                        return None;
                    }
                    el.major_axis = m.extend(0.0);
                    el.ratio = minor / m.length();
                }
                _ => {
                    // el eje menor: su distancia a la recta del eje mayor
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
            // se movió un punto de control: los puntos de ajuste ya no describen la curva (AutoCAD también los quita)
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
    // se rechaza lo degenerado: una línea de largo cero, un radio cero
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
        // el grip del medio lo mueve todo
        let moved = move_grip(&e, 1, DVec2::new(1.0, 1.0)).unwrap();
        let EntityKind::Line(l) = &moved.kind else { panic!() };
        assert_eq!((l.start, l.end), (DVec3::new(0.0, 1.0, 0.0), DVec3::new(2.0, 1.0, 0.0)));
        // sobre el otro extremo: se rechaza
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
