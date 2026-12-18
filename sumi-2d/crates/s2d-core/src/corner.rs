//! Empalme (Fillet) y Chaflán (Chamfer): la esquina entre dos líneas, o entre segmentos rectos de polilíneas (el
//! `LineCorner`, `cadFillet.DoFillet` y `cadChamfer.DoChamfer` de Gambas).
//!
//! Cada línea conserva el lado en que se la eligió; el otro extremo va a la esquina (cortado o alargado). Una
//! polilínea se explota primero y la esquina se hace entre sus partes.

use glam::DVec2;

use crate::curves;
use crate::entity::{Arc, Line};
use crate::{Drawing, Entity, EntityKind, Handle};

/// Lo que cambia una esquina: entidades editadas en su lugar, borradas, y nuevas.
#[derive(Debug, Default)]
pub struct Edit {
    pub changed: Vec<Entity>,
    pub deleted: Vec<Handle>,
    pub added: Vec<Entity>,
}

/// La esquina de dos líneas: dónde se cruzan, y para cada una la dirección hacia el lado que se queda, qué tan lejos
/// está su extremo lejano y cuál extremo (0 inicio, 1 final) se mueve.
struct Corner {
    x: DVec2,
    u: [DVec2; 2],
    far: [f64; 2],
    moves: [usize; 2],
    /// Entre las dos direcciones, de 0 a π
    angle: f64,
}

impl Corner {
    /// Dónde se corta la esquina a `dist` del cruce, en cada línea.
    fn cut_points(&self, dist: f64) -> [DVec2; 2] {
        [self.x + self.u[0] * dist, self.x + self.u[1] * dist]
    }
}

/// La recta elegida en `at`: los extremos de una LINE, o el segmento más cercano de la polilínea si es recto.
fn line_picked(e: &Entity, at: DVec2) -> Option<(DVec2, DVec2)> {
    match &e.kind {
        EntityKind::Line(l) => Some((l.start.truncate(), l.end.truncate())),
        EntityKind::LwPolyline(p) => curves::segment_at(p, at).1,
        _ => None,
    }
}

/// Si un clic en `at` sobre `e` elige una línea (para los mensajes de las herramientas).
pub fn picks_a_line(e: &Entity, at: DVec2) -> bool {
    line_picked(e, at).is_some()
}

// Calcula la esquina de dos líneas elegidas, o dice por qué no se puede (iguales, paralelas, sin largo).
fn corner(e1: &Entity, pick1: DVec2, e2: &Entity, pick2: DVec2) -> Result<Corner, String> {
    let (Some(l1), Some(l2)) = (line_picked(e1, pick1), line_picked(e2, pick2)) else {
        return Err("Pick a line or a straight segment of a polyline".into());
    };
    if e1.handle == e2.handle {
        let same = match &e1.kind {
            EntityKind::LwPolyline(p) => curves::segment_at(p, pick1).0 == curves::segment_at(p, pick2).0,
            _ => true,
        };
        if same {
            return Err("Pick two different lines".into());
        }
    }
    let (d1, d2) = (l1.1 - l1.0, l2.1 - l2.0);
    if d1.length() == 0.0 || d2.length() == 0.0 {
        return Err("A line has no length".into());
    }
    let (d1, d2) = (d1.normalize(), d2.normalize());
    let cross = d1.perp_dot(d2);
    if cross.abs() < 1e-9 {
        return Err("The lines are parallel".into());
    }
    // el cruce: el inicio de la primera línea más t veces su dirección
    let t = (l2.0 - l1.0).perp_dot(d2) / cross;
    let x = l1.0 + d1 * t;
    let (u1, far1, move1) = side(x, l1, d1, pick1)?;
    let (u2, far2, move2) = side(x, l2, d2, pick2)?;
    Ok(Corner { x, u: [u1, u2], far: [far1, far2], moves: [move1, move2], angle: u1.dot(u2).clamp(-1.0, 1.0).acos() })
}

/// El lado de la línea que se queda: el del punto elegido, o el del extremo más lejano si se eligió justo en el
/// cruce. Su dirección desde el cruce, la distancia al extremo que se queda, y el extremo que se mueve.
fn side(x: DVec2, (a, b): (DVec2, DVec2), d: DVec2, pick: DVec2) -> Result<(DVec2, f64, usize), String> {
    let (t0, t1, tp) = ((a - x).dot(d), (b - x).dot(d), (pick - x).dot(d));
    let mut sign = if tp.abs() > 1e-9 * (1.0 + t0.abs() + t1.abs()) {
        tp.signum()
    } else if t0.abs() >= t1.abs() {
        t0.signum()
    } else {
        t1.signum()
    };
    if sign == 0.0 {
        sign = 1.0;
    }
    let (far, moves) = if t0 * sign >= t1 * sign { (t0 * sign, 1) } else { (t1 * sign, 0) };
    if far <= 0.0 {
        return Err("The line ends at the corner".into());
    }
    Ok((d * sign, far, moves))
}

/// Dónde se guarda una línea de la esquina en la edición.
#[derive(Clone, Copy)]
enum Slot {
    Changed(usize),
    Added(usize),
}

impl Edit {
    fn get(&mut self, s: Slot) -> &mut Entity {
        match s {
            Slot::Changed(i) => &mut self.changed[i],
            Slot::Added(i) => &mut self.added[i],
        }
    }

    /// La línea a editar para un clic: la LINE misma, o la parte más cercana de la polilínea, explotada (una vez).
    fn line_for(&mut self, drw: &mut Drawing, e: &Entity, pick: DVec2) -> Slot {
        let EntityKind::LwPolyline(p) = &e.kind else {
            self.changed.push(e.clone());
            return Slot::Changed(self.changed.len() - 1);
        };
        let first = self.added.len();
        let start = if self.deleted.contains(&e.handle) {
            // el segundo clic sobre la misma polilínea: sus partes ya están aquí
            0
        } else {
            self.deleted.push(e.handle);
            for (_, kind) in curves::polyline_parts(p) {
                let mut part = e.clone();
                part.handle = drw.new_handle();
                part.kind = kind;
                self.added.push(part);
            }
            first
        };
        // la parte más cercana al clic
        let mut best = (f64::MAX, start);
        for (i, part) in self.added.iter().enumerate().skip(start) {
            let d = curves::distance_to(&part.kind, pick);
            if d < best.0 {
                best = (d, i);
            }
        }
        Slot::Added(best.1)
    }
}

/// Lleva ambas líneas a `dist` del cruce (cortadas o alargadas); devuelve la edición y la primera línea.
fn apply(drw: &mut Drawing, c: &Corner, e1: &Entity, pick1: DVec2, e2: &Entity, pick2: DVec2, dist: f64) -> (Edit, Entity) {
    let mut edit = Edit::default();
    let s1 = edit.line_for(drw, e1, pick1);
    let s2 = edit.line_for(drw, e2, pick2);
    let cut = c.cut_points(dist);
    for (k, s) in [s1, s2].into_iter().enumerate() {
        if let EntityKind::Line(l) = &mut edit.get(s).kind {
            let end = if c.moves[k] == 0 { &mut l.start } else { &mut l.end };
            *end = cut[k].extend(end.z);
        }
    }
    let first = edit.get(s1).clone();
    (edit, first)
}

/// Empalme: las dos líneas unidas por un arco de radio `radius` (0: sólo llevadas a su cruce).
pub fn fillet(drw: &mut Drawing, e1: &Entity, pick1: DVec2, e2: &Entity, pick2: DVec2, radius: f64) -> Result<Edit, String> {
    let c = corner(e1, pick1, e2, pick2)?;
    // los puntos de tangencia están a R / tan(ángulo / 2) del cruce
    let dist = radius / (c.angle / 2.0).tan();
    if dist >= c.far[0] || dist >= c.far[1] {
        return Err("Radius too large for these lines".into());
    }
    let (mut edit, look) = apply(drw, &c, e1, pick1, e2, pick2, dist);
    if radius > 0.0 {
        // el centro está en la bisectriz, a R / sen(ángulo / 2) del cruce
        let cut = c.cut_points(dist);
        let center = c.x + (c.u[0] + c.u[1]).normalize() * radius / (c.angle / 2.0).sin();
        let ang = |p: DVec2| (p - center).y.atan2((p - center).x).rem_euclid(std::f64::consts::TAU);
        // el arco corto (menos de 180°) entre los puntos de tangencia, en sentido antihorario
        let (mut start, mut end) = (ang(cut[0]), ang(cut[1]));
        if (end - start).rem_euclid(std::f64::consts::TAU) > std::f64::consts::PI {
            std::mem::swap(&mut start, &mut end);
        }
        let z = match &look.kind {
            EntityKind::Line(l) => l.start.z,
            _ => 0.0,
        };
        let mut arc = look.clone();
        arc.handle = drw.new_handle();
        arc.kind = EntityKind::Arc(Arc { center: center.extend(z), radius, start_angle: start, end_angle: end });
        edit.added.push(arc);
    }
    Ok(edit)
}

/// Chaflán: la esquina cortada por una línea a `dist` del cruce en cada línea (0: sólo llevadas a su cruce).
pub fn chamfer(drw: &mut Drawing, e1: &Entity, pick1: DVec2, e2: &Entity, pick2: DVec2, dist: f64) -> Result<Edit, String> {
    let c = corner(e1, pick1, e2, pick2)?;
    if dist >= c.far[0] || dist >= c.far[1] {
        return Err("Distance too large for these lines".into());
    }
    let (mut edit, look) = apply(drw, &c, e1, pick1, e2, pick2, dist);
    if dist > 0.0 {
        let cut = c.cut_points(dist);
        let z = match &look.kind {
            EntityKind::Line(l) => l.start.z,
            _ => 0.0,
        };
        let mut line = look.clone();
        line.handle = drw.new_handle();
        line.kind = EntityKind::Line(Line { start: cut[0].extend(z), end: cut[1].extend(z) });
        edit.added.push(line);
    }
    Ok(edit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{LwPolyline, LwVertex};
    use glam::DVec3;
    use std::f64::consts::FRAC_PI_2;

    fn ent(drw: &mut Drawing, kind: EntityKind) -> Entity {
        Entity {
            handle: drw.new_handle(),
            layer: "walls".into(),
            color: 3,
            line_width: -1,
            line_type: "BYLAYER".into(),
            line_type_scale: 1.0,
            paper_space: false,
            visible: true,
            extrusion: DVec3::Z,
            kind,
        }
    }

    fn line(drw: &mut Drawing, a: (f64, f64), b: (f64, f64)) -> Entity {
        ent(drw, EntityKind::Line(Line { start: DVec3::new(a.0, a.1, 0.0), end: DVec3::new(b.0, b.1, 0.0) }))
    }

    /// Los extremos de una línea, redondeados a 1e-9
    fn ends(e: &Entity) -> (DVec2, DVec2) {
        let EntityKind::Line(l) = &e.kind else { panic!("{e:?}") };
        let r = |p: DVec3| (p.truncate() * 1e9).round() / 1e9;
        (r(l.start), r(l.end))
    }

    #[test]
    fn fillet_two_lines_that_cross() {
        let mut drw = Drawing::blank();
        // una línea horizontal por x = 5 y una vertical; los lados que quedan: izquierda y arriba
        let h = line(&mut drw, (0.0, 0.0), (10.0, 0.0));
        let v = line(&mut drw, (5.0, -5.0), (5.0, 10.0));
        let edit = fillet(&mut drw, &h, DVec2::new(1.0, 0.0), &v, DVec2::new(5.0, 8.0), 2.0).unwrap();
        assert_eq!(edit.changed.len(), 2);
        assert_eq!(ends(&edit.changed[0]), (DVec2::ZERO, DVec2::new(3.0, 0.0)));
        assert_eq!(ends(&edit.changed[1]), (DVec2::new(5.0, 2.0), DVec2::new(5.0, 10.0)));
        let EntityKind::Arc(a) = &edit.added[0].kind else { panic!() };
        assert!(a.center.truncate().distance(DVec2::new(3.0, 2.0)) < 1e-9 && (a.radius - 2.0).abs() < 1e-12);
        // desde el punto de tangencia de la vertical (0°) al de la horizontal (270°)... por el camino corto: 270° a 0°
        assert!((a.start_angle - 3.0 * FRAC_PI_2).abs() < 1e-9 && a.end_angle.abs() < 1e-9, "{a:?}");
        assert_eq!((edit.added[0].layer.as_str(), edit.added[0].color), ("walls", 3));
        // radio 0: sólo hasta el cruce; demasiado grande: se rechaza
        let edit = fillet(&mut drw, &h, DVec2::new(1.0, 0.0), &v, DVec2::new(5.0, 8.0), 0.0).unwrap();
        assert!(edit.added.is_empty() && ends(&edit.changed[0]).1 == DVec2::new(5.0, 0.0));
        assert!(fillet(&mut drw, &h, DVec2::new(1.0, 0.0), &v, DVec2::new(5.0, 8.0), 6.0).is_err());
        // líneas paralelas
        let p = line(&mut drw, (0.0, 1.0), (10.0, 1.0));
        assert!(fillet(&mut drw, &h, DVec2::ZERO, &p, DVec2::new(0.0, 1.0), 1.0).is_err());
    }

    #[test]
    fn chamfer_a_polylines_own_corner() {
        let mut drw = Drawing::blank();
        let pl = ent(
            &mut drw,
            EntityKind::LwPolyline(LwPolyline {
                vertices: [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)].iter().map(|&(x, y)| LwVertex { at: DVec2::new(x, y), ..Default::default() }).collect(),
                closed: false,
                elevation: 0.0,
                constant_width: 0.0,
            }),
        );
        let edit = chamfer(&mut drw, &pl, DVec2::new(2.0, 0.0), &pl, DVec2::new(10.0, 8.0), 3.0).unwrap();
        // la polilínea desaparece, sus dos segmentos vienen como líneas (cortadas) y el chaflán las une
        assert_eq!(edit.deleted, vec![pl.handle]);
        assert_eq!(edit.added.len(), 3);
        assert_eq!(ends(&edit.added[0]), (DVec2::ZERO, DVec2::new(7.0, 0.0)));
        assert_eq!(ends(&edit.added[1]), (DVec2::new(10.0, 3.0), DVec2::new(10.0, 10.0)));
        assert_eq!(ends(&edit.added[2]), (DVec2::new(7.0, 0.0), DVec2::new(10.0, 3.0)));
        // el mismo segmento dos veces
        assert!(chamfer(&mut drw, &pl, DVec2::new(2.0, 0.0), &pl, DVec2::new(4.0, 0.0), 1.0).is_err());
    }
}
