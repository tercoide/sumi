//! Snaps a objetos (el `clsMouseTracking.CheckPOI3D` de Gambas): los puntos de interés de lo dibujado cerca del
//! ratón.
//!
//! Los fijos (extremos, medios, centros, cuadrantes, el punto de inserción de un bloque o texto, un punto) salen de
//! los datos de cada entidad y se listan una vez por cada cambio del dibujo; las intersecciones, los pies de
//! perpendicular y el punto más cercano se buscan sobre los trazos dibujados, como hace Gambas con sus trayectos
//! (arcos a 1/64 de vuelta). Gana el punto más cercano dentro de la tolerancia; "cercano" (nearest) sólo cuando no
//! hay otro al alcance.

use std::f64::consts::{FRAC_PI_2, TAU};

use glam::DVec2;

use crate::entity::LwVertex;
use crate::geometry::Shapes;
use crate::{Drawing, EntityKind};

/// Las clases de snap, como bits para los modos encendidos (las constantes `poi…` de Gambas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapKind {
    End = 1,
    Mid = 2,
    Quadrant = 4,
    Center = 16,
    Intersection = 32,
    Perpendicular = 64,
    Nearest = 128,
    /// Un punto de inserción (bloques, textos) o un POINT
    Node = 256,
    /// Desde el último punto de la herramienta hasta un círculo o arco
    Tangent = 512,
}

impl SnapKind {
    // todas las clases, en el orden en que aparecen en la barra de estado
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

/// Los modos encendidos por defecto: extremos, medios, centros, intersecciones y puntos de inserción.
pub const DEFAULT_MODES: u32 = 1 | 2 | 16 | 32 | 256;

// Un punto de snap: dónde está y de qué clase es.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapPoint {
    pub at: DVec2,
    pub kind: SnapKind,
}

// Los puntos de un arco o círculo: extremos (si es arco), medio, centro y los cuadrantes que caen en él.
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

// Los puntos de una polilínea: vértices, medios de cada tramo y, en los tramos con bulge, el centro del arco.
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
        // un arco: su medio está a la altura del bulge sobre el medio de la cuerda; su centro sale del ángulo incluido
        let chord = b.at - a.at;
        let len = chord.length();
        if len == 0.0 {
            continue;
        }
        let normal = DVec2::new(chord.y, -chord.x) / len;
        let sagitta = a.bulge * len / 2.0;
        out.push(SnapPoint { at: (a.at + b.at) / 2.0 + normal * sagitta, kind: SnapKind::Mid });
        // el centro está un radio atrás del medio del arco (radio y flecha con el signo del bulge)
        let theta = 4.0 * a.bulge.atan();
        let r = len / (2.0 * (theta / 2.0).sin());
        out.push(SnapPoint { at: (a.at + b.at) / 2.0 + normal * (sagitta - r), kind: SnapKind::Center });
    }
}

/// Los puntos de snap fijos de las entidades de un bloque (el de una hoja).
pub fn points(drw: &Drawing, block: &str) -> Vec<SnapPoint> {
    let mut out = Vec::new();
    let Some(b) = drw.blocks.get(block) else { return out };
    for e in b.entities.values() {
        entity_points(drw, e, &mut out);
    }
    out
}

/// Los puntos de snap fijos de una entidad de una hoja, agregados a `out` (ninguno si no se muestra)
pub fn entity_points(drw: &Drawing, e: &crate::Entity, out: &mut Vec<SnapPoint>) {
    {
        if !e.visible || drw.layers.get(&e.layer).is_some_and(|l| !l.visible || l.frozen) {
            return;
        }
        // se trabaja con la entidad ya vista desde arriba
        let mut e = e.clone();
        e.to_world();
        let p = |v: glam::DVec3| v.truncate();
        let mut push = |at: DVec2, kind: SnapKind| out.push(SnapPoint { at, kind });
        // cada género ofrece sus puntos según su geometría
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

// El pie de la perpendicular desde `p` a la recta a-b, y el parámetro t (0 en a, 1 en b).
fn foot(p: DVec2, a: DVec2, b: DVec2) -> (DVec2, f64) {
    let ab = b - a;
    let t = if ab.length_squared() > 0.0 { (p - a).dot(ab) / ab.length_squared() } else { 0.0 };
    (a + ab * t, t)
}

// El cruce de los segmentos a-b y c-d, si existe (con una pequeña tolerancia en los extremos).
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

/// El punto de snap para el ratón en `p`: el más cercano de los modos encendidos dentro de `tolerance` (unidades del
/// dibujo). `from` es el último punto de la herramienta, para el pie de la perpendicular.
pub fn find(fixed: &[SnapPoint], shapes: &Shapes, p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
    find_parts(&[(fixed, shapes)], p, tolerance, modes, from)
}

/// `find` sobre un dibujo guardado en partes (cada una con sus puntos fijos y formas; quien llama deja fuera las
/// lejanas al ratón): lo que se cruza entre partes se encuentra como dentro de una.
pub fn find_parts(parts: &[(&[SnapPoint], &Shapes)], p: DVec2, tolerance: f64, modes: u32, from: Option<DVec2>) -> Option<SnapPoint> {
    let on = |k: SnapKind| modes & k.bit() != 0;
    // `offer` se queda con el punto más cercano al ratón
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
    // los segmentos al alcance del ratón
    let wants = on(SnapKind::Intersection) || on(SnapKind::Perpendicular) || on(SnapKind::Nearest);
    if wants {
        // cada segmento con su trazo (parte, índice): los tramos de un mismo trazo no se cruzan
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
                    // los tramos de un trazo se encuentran en sus vértices: eso no son intersecciones
                    if si == sj {
                        continue;
                    }
                    if let Some(x) = cross(*a, *b, *c, *d) {
                        offer(SnapPoint { at: x, kind: SnapKind::Intersection }, &mut best);
                    }
                }
            }
        }
        // el pie de la perpendicular desde el último punto de la herramienta
        if let (true, Some(f)) = (on(SnapKind::Perpendicular), from) {
            for (a, b, _) in &near {
                let (q, t) = foot(f, *a, *b);
                if (0.0..=1.0).contains(&t) {
                    offer(SnapPoint { at: q, kind: SnapKind::Perpendicular }, &mut best);
                }
            }
        }
        // "cercano" sólo si nada más estuvo al alcance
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

// La distancia de `p` al segmento a-b (al extremo más cercano si el pie cae fuera).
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
        // media circunferencia de radio 1 de (0,0) a (2,0), antihoraria (bulge 1): bajo la cuerda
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
        // sólo "cercano" encendido: el pie en la línea más cercana
        let s = find(&[], &shapes, DVec2::new(0.5, 0.05), 0.2, SnapKind::Nearest.bit(), None).unwrap();
        assert_eq!(s.at, DVec2::new(0.5, 0.0));
    }
}

/// Los puntos de tangencia desde `from` a un círculo o arco (centro, radio, ángulos inicial y final; un círculo
/// entero cuando los ángulos son None), como el `TangentPoint` de Gambas: ninguno cuando `from` está dentro o sobre él.
pub fn tangent_points(center: DVec2, radius: f64, range: Option<(f64, f64)>, from: DVec2) -> Vec<DVec2> {
    // dentro o sobre el círculo no hay tangentes
    let d = from - center;
    let dist = d.length();
    if radius <= 0.0 || dist <= radius * (1.0 + 1e-9) {
        return vec![];
    }
    // los dos puntos de tangencia: a lo largo de la línea al centro y de lado
    let along = radius * radius / dist / dist;
    let across = radius * (dist * dist - radius * radius).sqrt() / dist / dist;
    [-1.0, 1.0]
        // en un arco, sólo los que caen dentro de su rango de ángulos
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
        // círculo unitario, desde (2,0): los puntos están en x = 1/2, y = +-sqrt(3)/2
        let t = tangent_points(DVec2::ZERO, 1.0, None, DVec2::new(2.0, 0.0));
        assert_eq!(t.len(), 2);
        for q in t {
            assert!((q.x - 0.5).abs() < 1e-9 && (q.y.abs() - 0.75f64.sqrt()).abs() < 1e-9, "{q}");
        }
        assert!(tangent_points(DVec2::ZERO, 1.0, None, DVec2::new(0.5, 0.0)).is_empty());
        // un arco sólo sobre la mitad superior
        assert_eq!(tangent_points(DVec2::ZERO, 1.0, Some((0.0, std::f64::consts::PI)), DVec2::new(2.0, 0.0)).len(), 1);
    }
}
