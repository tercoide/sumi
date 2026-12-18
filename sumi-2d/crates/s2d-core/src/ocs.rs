//! Entidades dibujadas desde abajo: extrusión (0, 0, −1). GambasCAD es 2D, así que al leerlas se convierten en la
//! misma entidad vista desde arriba (extrusión +Z), como hace el `DeExtrude` de Gambas.
//!
//! El DXF guarda algunos géneros en su propio sistema de coordenadas (OCS: CIRCLE, ARC, LWPOLYLINE, POLYLINE 2D,
//! SOLID, INSERT, TEXT / ATTRIB / ATTDEF, HATCH); con extrusión −Z ese sistema tiene la X invertida (el algoritmo
//! del eje arbitrario da OCS (x, y, z) = WCS (−x, y, −z)), así que se espejan en X. Los otros (LINE, POINT,
//! 3DFACE, ELLIPSE, SPLINE, MTEXT, LEADER, MLINE…) ya tienen sus puntos en coordenadas del mundo: quedan donde
//! están, y una ELLIPSE sólo corre en el otro sentido. Gambas espejaba todos los géneros, lo que movía a éstos
//! al lado equivocado.
//!
//! Los textos conservan su rotación, pues Gambas los deja legibles en vez de espejar las letras.

use std::f64::consts::PI;

use glam::{DVec2, DVec3};

use crate::entity::{HatchEdge, Spline};
use crate::{Entity, EntityKind};

impl Entity {
    /// Verdadero para una extrusión de (0, 0, −1).
    pub fn seen_from_below(&self) -> bool {
        self.extrusion.x.abs() < 1e-12 && self.extrusion.y.abs() < 1e-12 && self.extrusion.z < 0.0
    }

    /// Convierte una entidad vista desde abajo en la misma vista desde arriba; las otras quedan como están.
    pub fn to_world(&mut self) {
        if !self.seen_from_below() {
            return;
        }
        // `m` espeja un punto en X; `m2` lo mismo para puntos 2D
        let m = |p: &mut DVec3| p.x = -p.x;
        let m2 = |p: &mut DVec2| p.x = -p.x;
        // cada género espeja sus puntos y ajusta ángulos y sentidos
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
            // una polilínea 3D o una malla está en coordenadas del mundo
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
                // un relleno sólido no tiene patrón que girar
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
            // ya en coordenadas del mundo (un TEXT de DXF leído como MTEXT lo espejó el lector)
            _ => {}
        }
        // ya está vista desde arriba
        self.extrusion = DVec3::Z;
    }
}

/// Un borde de achurado en el OCS espejado. Los arcos y elipses en sentido horario se escriben antes en sentido
/// antihorario (sus ángulos del archivo están espejados: el rango antihorario es −fin..−inicio), y luego se espejan.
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

// Espeja en X los puntos de control, de ajuste y las tangentes de una spline.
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
