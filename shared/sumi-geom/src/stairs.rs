//! Escaleras como las construye Gambas (`Stairs.Pieces`, `FlightProfile`, `cadStair.BuildGeometry`): rectas (con un descanso
//! si están partidas), en L, en U y en espiral, losas de hormigón con cintura. Cada tramo es su perfil en su plano vertical
//! (los escalones arriba, la cintura bajo ellos, cortada por el piso al pie o siguiendo bajo un descanso) extruido a lo ancho;
//! los descansos y las cuñas de una espiral son losas.

use glam::{DVec2, DVec3};
use sumi_file::data::StairData;

use crate::builder::{darker, Geo};

const ARC_STEP: f64 = 0.2618;

pub enum Piece {
    /// El medio del pie de su primera contrahuella, adonde sube, donde empieza, sus contrahuellas, cuánto tiene de descanso
    /// adelante (0: llega a un nivel), si empieza desde un descanso
    Flight { o: DVec2, dir: DVec2, y: f64, n: usize, after: f64, on_landing: bool },
    /// Esquinas (x, z), su tope, y sus partes para las placas del cálculo (un descanso en U tiene tres: bajo cada
    /// tramo y el hueco entre ellos)
    Landing { quad: Vec<DVec2>, y: f64, parts: Vec<Vec<DVec2>> },
    /// El escalón de una espiral: su contorno, su tope
    Wedge { poly: Vec<DVec2>, y: f64 },
}

fn shape(d: &StairData) -> &str {
    match d.shape.as_str() {
        "l" | "L" => "L",
        "u" | "U" => "U",
        "spiral" => "spiral",
        _ => "straight",
    }
}

/// `Stairs.Pieces`
pub fn pieces(p: DVec3, d: &StairData) -> Vec<Piece> {
    let w = d.width;
    let n = crate::holes::stair_count(d);
    if d.height <= 0.0 || n < 1 {
        return vec![];
    }
    let r = d.height / n as f64;
    let t = crate::holes::stair_tread(d, n);
    let two = matches!(shape(d), "L" | "U") || (shape(d) == "straight" && d.split > 0);
    let n1 = if two { (n / 2).max(1) } else { n };
    let n2 = n - n1;
    let (ux, uz) = (d.rotation.to_radians().sin(), d.rotation.to_radians().cos());
    let sign = if d.turn.eq_ignore_ascii_case("left") { -1.0 } else { 1.0 };
    let (u, rr) = (DVec2::new(ux, uz), DVec2::new(-uz * sign, ux * sign));
    let o = DVec2::new(p.x, p.z);
    let y0 = p.y;
    let run1 = (n1 as f64 - 1.0) * t;
    let l = if shape(d) == "L" || d.landing <= 0.0 { w } else { d.landing };
    let quad = |s: DVec2, c0: f64, c1: f64, s0: f64, s1: f64| vec![s + rr * c0 + u * s0, s + rr * c1 + u * s0, s + rr * c1 + u * s1, s + rr * c0 + u * s1];
    let flight = |o: DVec2, dir: DVec2, y: f64, n: usize, after: f64, on_landing: bool| Piece::Flight { o, dir, y, n, after, on_landing };
    let s1 = o + u * run1;
    let ly = y0 + n1 as f64 * r;
    match shape(d) {
        "spiral" => {
            let fin = d.radius;
            let c = o + rr * (fin + w / 2.0);
            let rm = fin + w / 2.0;
            let total = if rm > 0.0 { (n as f64 - 1.0) * t / rm } else { 0.0 };
            if n < 2 || total <= 0.0 {
                return vec![];
            }
            let around = |rad: f64, a: f64| c + (-rr * a.cos() + u * a.sin()) * rad;
            let fa = total / (n as f64 - 1.0);
            (1..n)
                .map(|k| {
                    let (a0, a1) = ((k - 1) as f64 * fa, k as f64 * fa);
                    let m = (((a1 - a0) / ARC_STEP).ceil() as usize).max(1);
                    let mut poly: Vec<DVec2> = (0..=m).map(|i| around(fin + w, a0 + (a1 - a0) * i as f64 / m as f64)).collect();
                    if fin > 1e-6 {
                        poly.extend((0..=m).rev().map(|i| around(fin, a0 + (a1 - a0) * i as f64 / m as f64)));
                    } else {
                        poly.push(c);
                    }
                    Piece::Wedge { poly, y: y0 + k as f64 * r }
                })
                .collect()
        }
        "straight" if n2 > 0 => vec![
            flight(o, u, y0, n1, l, false),
            Piece::Landing { quad: quad(s1, -w / 2.0, w / 2.0, 0.0, l), y: ly, parts: vec![quad(s1, -w / 2.0, w / 2.0, 0.0, l)] },
            flight(s1 + u * l, u, ly, n2, 0.0, true),
        ],
        "straight" => vec![flight(o, u, y0, n1, 0.0, false)],
        "L" => vec![
            flight(o, u, y0, n1, w, false),
            Piece::Landing { quad: quad(s1, -w / 2.0, w / 2.0, 0.0, w), y: ly, parts: vec![quad(s1, -w / 2.0, w / 2.0, 0.0, w)] },
            flight(s1 + u * (w / 2.0) + rr * (w / 2.0), rr, ly, n2, 0.0, true),
        ],
        _ => vec![
            flight(o, u, y0, n1, l, false),
            Piece::Landing {
                quad: quad(s1, -w / 2.0, 1.5 * w + d.gap, 0.0, l),
                y: ly,
                parts: [(-w / 2.0, w / 2.0), (w / 2.0, w / 2.0 + d.gap), (w / 2.0 + d.gap, 1.5 * w + d.gap)].iter().map(|&(a, b)| quad(s1, a, b, 0.0, l)).collect(),
            },
            flight(s1 + rr * (w + d.gap), -u, ly, n2, 0.0, true),
        ],
    }
}

/// `Stairs.FlightProfile`: el contorno (s a lo largo desde el pie, y) y los triángulos de su tapa.
fn flight_profile(n: usize, tread: f64, riser: f64, waist: f64, y0: f64, after: f64, on_landing: bool) -> (Vec<DVec2>, Vec<[DVec2; 3]>) {
    let p = DVec2::new;
    let m = riser / tread;
    let off = waist * (1.0 + m * m).sqrt();
    let run = (n as f64 - 1.0) * tread;
    let floor = if on_landing { y0 - waist } else { y0 };
    let mut se = run;
    let mut yb = 0.0;
    if after > 0.0 {
        yb = y0 + n as f64 * riser - waist;
        se = run.max(((yb - y0 + off) / m).min(run + after));
    }
    let mut c: Vec<DVec2> = vec![p(0.0, y0)];
    let mut tris: Vec<[DVec2; 3]> = Vec::new();
    for k in 1..n {
        let (a, b) = ((k - 1) as f64 * tread, k as f64 * tread);
        c.push(p(a, y0 + k as f64 * riser));
        c.push(p(b, y0 + k as f64 * riser));
        tris.push([p(a, y0 + (k - 1) as f64 * riser), p(b, y0 + k as f64 * riser), p(a, y0 + k as f64 * riser)]);
    }
    if se > run + 1e-9 {
        c.push(p(run, yb));
        c.push(p(se, yb));
    }
    let mut cuts = vec![0.0];
    let sf = (floor - y0 + off) / m;
    if sf > 1e-9 && sf < se - 1e-9 {
        cuts.push(sf);
    }
    if run > 1e-9 && run < se - 1e-9 {
        cuts.push(run);
    }
    cuts.push(se);
    cuts.sort_by(f64::total_cmp);
    let bottom = |s: f64| floor.max(y0 + s * m - off);
    for &s in cuts.iter().rev() {
        let q = p(s, bottom(s));
        if c.last().is_none_or(|l| l.distance(q) > 1e-9) {
            c.push(q);
        }
    }
    for w in cuts.windows(2) {
        let (sa, sb) = (w[0], w[1]);
        if sb - sa < 1e-9 {
            continue;
        }
        let (ba, bb) = (bottom(sa), bottom(sb));
        let (ta, tb) = if sa >= run - 1e-9 { (yb, yb) } else { (y0 + sa * m, y0 + sb * m) };
        if ta - ba > 1e-9 {
            tris.push([p(sa, ba), p(sb, bb), p(sa, ta)]);
        }
        if tb - bb > 1e-9 {
            tris.push([p(sb, bb), p(sb, tb), p(sa, ta)]);
        }
    }
    (clean(c), tris)
}

/// Sin puntos repetidos ni alineados (cerrado).
fn clean(f: Vec<DVec2>) -> Vec<DVec2> {
    let n = f.len();
    let g: Vec<DVec2> = (0..n).filter(|&i| f[i].distance(f[(i + n - 1) % n]) >= 1e-9).map(|i| f[i]).collect();
    let n = g.len();
    (0..n)
        .filter(|&i| {
            let a = g[i] - g[(i + n - 1) % n];
            let b = g[(i + 1) % n] - g[i];
            !(a.perp_dot(b).abs() < 1e-12 && a.dot(b) > 0.0)
        })
        .map(|i| g[i])
        .collect()
}

/// El hormigón de la escalera (`Stairs.Volume`): el perfil de cada tramo a lo ancho, los descansos y las cuñas de una espiral.
pub fn volume(p: DVec3, d: &StairData) -> f64 {
    let n = crate::holes::stair_count(d);
    if d.height <= 0.0 || n < 1 {
        return 0.0;
    }
    let r = d.height / n as f64;
    let tread = crate::holes::stair_tread(d, n);
    let area = |q: &[DVec2]| {
        let m = q.len();
        ((0..m).map(|i| q[i].perp_dot(q[(i + 1) % m])).sum::<f64>() / 2.0).abs()
    };
    pieces(p, d)
        .iter()
        .map(|pc| match pc {
            Piece::Flight { y, n, after, on_landing, .. } => d.width * area(&flight_profile(*n, tread, r, d.waist, *y, *after, *on_landing).0),
            Piece::Landing { quad, .. } => area(quad) * d.waist,
            Piece::Wedge { poly, .. } => area(poly) * (r + d.waist),
        })
        .sum()
}

/// La malla de la escalera (`cadStair.BuildGeometry`).
pub fn build(g: &mut Geo, p: DVec3, d: &StairData, colour: [f32; 4]) -> bool {
    let n = crate::holes::stair_count(d);
    if d.height <= 0.0 || n < 1 {
        return false;
    }
    let (w, waist) = (d.width, d.waist);
    let r = d.height / n as f64;
    let tread = crate::holes::stair_tread(d, n);
    let edge = darker(colour);
    for piece in pieces(p, d) {
        match piece {
            Piece::Flight { o, dir, y, n, after, on_landing } => {
                let (c, tris) = flight_profile(n, tread, r, waist, y, after, on_landing);
                // de un lado de su ancho al otro: o es su medio, (-dz, dx) su derecha
                let side = DVec2::new(-dir.y, dir.x);
                let start = o - side * (w / 2.0);
                let at = |q: DVec2, across: f64| {
                    let h = start + dir * q.x + side * across;
                    DVec3::new(h.x, q.y, h.y)
                };
                for t in &tris {
                    g.tri(at(t[0], 0.0), at(t[2], 0.0), at(t[1], 0.0), colour);
                    g.tri(at(t[0], w), at(t[1], w), at(t[2], w), colour);
                }
                let m = c.len();
                for i in 0..m {
                    let (a, b) = (c[i], c[(i + 1) % m]);
                    g.quad(at(a, 0.0), at(b, 0.0), at(b, w), at(a, w), colour);
                    g.line(at(a, 0.0), at(b, 0.0), edge);
                    g.line(at(a, w), at(b, w), edge);
                    g.line(at(a, 0.0), at(a, w), edge);
                }
            }
            Piece::Landing { quad, y, .. } => g.plate(&quad, &[], y - waist, y, colour, edge),
            Piece::Wedge { poly, y } => g.plate(&poly, &[], y - r - waist, y, colour, edge),
        }
    }
    true
}

/// Lo que muestra una escalera en una planta (`cadStair.PlanEdges`), en x, z: los contornos de sus tramos, descansos y los
/// escalones de una espiral, la línea de cada huella, y la línea de marcha por su medio con su flecha arriba.
#[derive(Default, Debug)]
pub struct PlanSymbol {
    pub rings: Vec<Vec<DVec2>>,
    pub treads: Vec<(DVec2, DVec2)>,
    pub walk: Vec<(DVec2, DVec2)>,
}

/// `cadStair.PlanEdges`
pub fn plan_symbol(p: DVec3, d: &StairData) -> PlanSymbol {
    let mut s = PlanSymbol::default();
    let n_all = crate::holes::stair_count(d);
    if d.height <= 0.0 || n_all < 1 {
        return s;
    }
    let w = d.width;
    let t = crate::holes::stair_tread(d, n_all);
    let mut walk: Vec<DVec2> = Vec::new();
    let mut prev: Option<(DVec2, DVec2, f64)> = None; // the last flight's top, its direction and landing ahead
    for piece in pieces(p, d) {
        match piece {
            Piece::Flight { o, dir, n, after, .. } => {
                let side = DVec2::new(-dir.y, dir.x);
                let run = (n as f64 - 1.0) * t;
                let (a, b) = (o - side * (w / 2.0), o + side * (w / 2.0));
                s.rings.push(vec![a, b, b + dir * run, a + dir * run]);
                for k in 1..n.saturating_sub(1) {
                    let f = dir * (k as f64 * t);
                    s.treads.push((a + f, b + f));
                }
                // entre dos tramos la línea pasa por el medio del descanso
                if let Some((e, pd, l)) = prev {
                    walk.push(e);
                    walk.push(e + pd * (l / 2.0));
                    walk.push(e + pd * (l / 2.0));
                    walk.push(o - dir * (l / 2.0));
                    walk.push(o - dir * (l / 2.0));
                    walk.push(o);
                }
                let top = o + dir * run;
                walk.push(o);
                walk.push(top);
                prev = Some((top, dir, after));
            }
            Piece::Landing { quad, .. } => s.rings.push(quad),
            Piece::Wedge { poly, .. } => {
                let m = poly.iter().copied().sum::<DVec2>() / poly.len().max(1) as f64;
                if let Some(&last) = walk.last() {
                    walk.push(last);
                    walk.push(m);
                } else {
                    walk.push(m);
                    walk.push(m);
                }
                s.rings.push(poly);
            }
        }
    }
    for c in walk.chunks_exact(2) {
        if (c[1] - c[0]).length() > 1e-9 {
            s.walk.push((c[0], c[1]));
        }
    }
    // la flecha en su tope
    if let Some(&(a, b)) = s.walk.last() {
        let u = (b - a).normalize_or_zero();
        let size = (w / 4.0).min(0.25);
        let n = DVec2::new(-u.y, u.x);
        s.walk.push((b, b - u * size + n * (size / 2.0)));
        s.walk.push((b, b - u * size - n * (size / 2.0)));
    }
    s
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    #[test]
    fn a_straight_stair_shows_all_its_treads() {
        let d = StairData { shape: "straight".into(), height: 2.8, width: 1.2, ..Default::default() };
        let s = plan_symbol(DVec3::ZERO, &d);
        let n = crate::holes::stair_count(&d);
        assert_eq!(s.rings.len(), 1);
        assert_eq!(s.treads.len(), n - 2);
        // la línea de marcha, luego los dos trazos de su flecha
        assert_eq!(s.walk.len(), 3);
        let d = StairData { shape: "U".into(), height: 2.8, width: 1.2, ..Default::default() };
        let s = plan_symbol(DVec3::ZERO, &d);
        assert_eq!(s.rings.len(), 3);
    }
}
