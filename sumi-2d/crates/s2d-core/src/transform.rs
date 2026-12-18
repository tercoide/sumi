//! Mover, girar, escalar y espejar entidades (los `Translate`, `Rotate`, `Scale`, `Mirror` de cada clase de entidad
//! de Gambas): una sola similitud aplicada a los puntos, vectores, tamaños y ángulos de cada género.
//!
//! Los arcos siguen siendo antihorarios (un espejo intercambia sus extremos), los textos siguen siendo legibles
//! tras un espejo (el MIRRTEXT 0 de AutoCAD: el texto se mueve, sus letras no se dan vuelta), los bloques insertados
//! espejados reciben una escala Y negativa. Las entidades vistas desde abajo se giran antes para verlas desde arriba.

use std::f64::consts::{PI, TAU};

use glam::{DAffine2, DVec2, DVec3};

use crate::entity::{HatchEdge, LwVertex, Spline};
use crate::{Entity, EntityKind};

/// Una similitud del plano: `p' = m p`, con m un giro, una escala uniforme, un espejo opcional y un desplazamiento.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similarity {
    pub m: DAffine2,
}

impl Similarity {
    // Un desplazamiento de `d`.
    pub fn translation(d: DVec2) -> Similarity {
        Similarity { m: DAffine2::from_translation(d) }
    }

    /// Gira `angle` radianes en sentido antihorario alrededor de `base`.
    pub fn rotation(base: DVec2, angle: f64) -> Similarity {
        Similarity { m: DAffine2::from_translation(base) * DAffine2::from_angle(angle) * DAffine2::from_translation(-base) }
    }

    // Escala por `factor` respecto de `base`.
    pub fn scaling(base: DVec2, factor: f64) -> Similarity {
        Similarity { m: DAffine2::from_translation(base) * DAffine2::from_scale(DVec2::splat(factor)) * DAffine2::from_translation(-base) }
    }

    /// Espeja respecto de la recta por `a` con dirección `angle`.
    pub fn mirror(a: DVec2, angle: f64) -> Similarity {
        let (s, c) = (2.0 * angle).sin_cos();
        let reflect = DAffine2::from_cols_array(&[c, s, s, -c, 0.0, 0.0]);
        Similarity { m: DAffine2::from_translation(a) * reflect * DAffine2::from_translation(-a) }
    }

    /// El factor de escala.
    pub fn factor(&self) -> f64 {
        self.m.matrix2.determinant().abs().sqrt()
    }

    // Si la similitud invierte la orientación (tiene un espejo).
    pub fn mirrors(&self) -> bool {
        self.m.matrix2.determinant() < 0.0
    }

    // Aplica la similitud a un punto 3D (la Z no cambia) o 2D, y a un vector 3D o 2D (sin desplazamiento).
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

    /// A dónde va una dirección (radianes).
    pub fn angle(&self, a: f64) -> f64 {
        let d = self.m.transform_vector2(DVec2::new(a.cos(), a.sin()));
        d.y.atan2(d.x)
    }

    /// La dirección de un texto tras el cambio: como `angle` sin espejo; con uno, la dirección espejada o su opuesta,
    /// la más cercana a la propia del texto (para que se siga leyendo de izquierda a derecha).
    pub fn text_angle(&self, a: f64) -> f64 {
        let t = self.angle(a);
        if !self.mirrors() {
            return t;
        }
        let near = |x: f64| ((x - a + PI).rem_euclid(TAU) - PI).abs();
        let flipped = t + PI;
        if near(flipped) < near(t) - 1e-9 { flipped } else { t }
    }

    /// Los extremos de un arco tras el cambio, aún antihorarios.
    pub fn arc(&self, start: f64, end: f64) -> (f64, f64) {
        if self.mirrors() { (self.angle(end), self.angle(start)) } else { (self.angle(start), self.angle(end)) }
    }
}

// Un ángulo normalizado a 0..2π.
fn norm(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

// Transforma los vértices de una polilínea: posición, anchos y bulge (que cambia de signo con un espejo).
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

// Transforma una spline: puntos de control y de ajuste, y tangentes.
fn spline(sp: &mut Spline, t: &Similarity) {
    for p in sp.control_points.iter_mut().chain(sp.fit_points.iter_mut()) {
        *p = t.point(*p);
    }
    for v in [&mut sp.start_tangent, &mut sp.end_tangent].into_iter().flatten() {
        *v = t.vector(*v);
    }
}

/// Aplica `t` a una entidad (sus atributos también). El bloque de una cota es del dibujo: `Drawing::transform` lo mueve.
pub fn transform(e: &mut Entity, t: &Similarity) {
    e.to_world();
    // cada género transforma sus puntos, longitudes y ángulos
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
                // el eje menor se da vuelta: el parámetro t pasa a −t, los extremos se intercambian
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
            // el marco del texto: su ancho se escala, sus extremos se mueven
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
            // el punto 12 (índice 2) es el punto de inserción del clon de AutoCAD, sin uso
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
                            // los ángulos de un borde horario se miden en sentido horario (DXF): se pasan a direcciones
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
                            // el parámetro t pasa a −t en el marco espejado: los mismos valores, al revés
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
            // un viewport sigue derecho: su centro se mueve y su tamaño se escala; sigue mostrando el mismo Modelo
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
        // la mitad superior de un círculo unitario, espejada respecto del eje Y: sigue siendo la mitad superior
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

/// Lo que hace Stretch con una entidad.
#[derive(Debug, Clone, PartialEq)]
pub enum Stretched {
    Unchanged,
    /// Se mueve toda (el bloque propio de una cota también)
    Whole,
    Changed(Entity),
}

/// Estirar (el `Translate` de Gambas con sólo los puntos elegidos): los puntos `caught` por la ventana de selección
/// se mueven `d`, los demás se quedan. Las líneas, polilíneas, splines, sólidos, caras 3D, guías, MLINE y el centro y
/// el extremo del eje de una elipse se mueven punto por punto; un achurado mueve los contornos atrapados por
/// completo; los textos, inserts, círculos, arcos, puntos, imágenes y viewports se mueven enteros cuando se atrapa su
/// punto de referencia. Una cota se mueve entera cuando se atrapan todos sus puntos, si no se queda (aún no se
/// puede reconstruir).
pub fn stretch(e: &Entity, caught: &dyn Fn(DVec2) -> bool, d: DVec2) -> Stretched {
    let mut out = e.clone();
    let mut moved = false;
    // `mv` mueve un punto si lo atrapa la ventana y anota que algo se movió
    let mut mv = |p: &mut DVec3| {
        if caught(p.truncate()) {
            *p += d.extend(0.0);
            moved = true;
        }
    };
    let whole_if = |p: DVec3| if caught(p.truncate()) { Stretched::Whole } else { Stretched::Unchanged };
    match &mut out.kind {
        EntityKind::Line(l) => {
            mv(&mut l.start);
            mv(&mut l.end);
        }
        EntityKind::Ray(r) => {
            mv(&mut r.base);
            mv(&mut r.through);
        }
        EntityKind::LwPolyline(p) => {
            for v in &mut p.vertices {
                let mut q = v.at.extend(0.0);
                mv(&mut q);
                v.at = q.truncate();
            }
        }
        EntityKind::Polyline(p) => p.vertices.iter_mut().for_each(|v| mv(&mut v.at)),
        EntityKind::Spline(s) => {
            s.control_points.iter_mut().for_each(&mut mv);
            s.fit_points.iter_mut().for_each(&mut mv);
        }
        EntityKind::Solid(s) => s.corners.iter_mut().for_each(&mut mv),
        EntityKind::Face3d(f) => f.corners.iter_mut().for_each(&mut mv),
        EntityKind::Leader(l) => l.points.iter_mut().for_each(&mut mv),
        EntityKind::MLine(m) => m.vertices.iter_mut().for_each(|v| mv(&mut v.at)),
        EntityKind::Ellipse(el) => {
            // el extremo del eje es un punto propio: se queda donde está si sólo se mueve el centro
            let mut end = el.center + el.major_axis;
            mv(&mut el.center);
            mv(&mut end);
            el.major_axis = end - el.center;
        }
        // un achurado: cada contorno atrapado entero se mueve; si lo son todos, se mueve todo
        EntityKind::Hatch(h) => {
            let mut any = false;
            let mut all = true;
            let bare = h_without_loops(h);
            for l in &mut h.loops {
                let pts: Vec<DVec2> = l.edges.iter().flat_map(crate::geometry::hatch_edge).collect();
                if !pts.is_empty() && pts.iter().all(|p| caught(*p)) {
                    let mut one = Entity { kind: EntityKind::Hatch(crate::entity::Hatch { loops: vec![l.clone()], ..bare.clone() }), ..e.clone() };
                    transform(&mut one, &Similarity::translation(d));
                    if let EntityKind::Hatch(x) = one.kind {
                        *l = x.loops.into_iter().next().unwrap_or_else(|| l.clone());
                    }
                    any = true;
                } else {
                    all = false;
                }
            }
            if all && any {
                return Stretched::Whole;
            }
            moved = any;
        }
        EntityKind::Dimension(dim) => {
            let pts: Vec<DVec3> = dim.points.iter().enumerate().filter(|(i, p)| *i == 0 || **p != DVec3::ZERO).map(|(_, p)| *p).collect();
            return if !pts.is_empty() && pts.iter().all(|p| caught(p.truncate())) { Stretched::Whole } else { Stretched::Unchanged };
        }
        // estos géneros se mueven enteros si se atrapa su punto de referencia
        EntityKind::Point(p) => return whole_if(p.at),
        EntityKind::Circle(c) => return whole_if(c.center),
        EntityKind::Arc(a) => return whole_if(a.center),
        EntityKind::MText(m) => return whole_if(m.at),
        EntityKind::Attdef(a) | EntityKind::Attrib(a) => return whole_if(a.at),
        EntityKind::Insert(i) | EntityKind::Table(i) => return whole_if(i.at),
        EntityKind::Image(i) => return whole_if(i.at),
        EntityKind::MultiLeader(m) => return whole_if(m.text_at),
        EntityKind::Viewport(v) => return whole_if(((v.min + v.max) / 2.0).extend(0.0)),
    }
    if moved { Stretched::Changed(out) } else { Stretched::Unchanged }
}

/// Los datos de un achurado sin sus contornos, para mover un contorno solo.
fn h_without_loops(h: &crate::entity::Hatch) -> crate::entity::Hatch {
    crate::entity::Hatch { loops: vec![], ..h.clone() }
}
