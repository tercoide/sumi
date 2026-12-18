//! Lo que corta una losa de nivel (`Plumbing.SlabHoles`): conductos y pozos que cruzan su altura, las escaleras que
//! llegan a ella y los pozos de ascensor que se detienen allí, cada uno sólo cuando cae por completo dentro de la losa. Los
//! huecos de los conductos de aire todavía no están aquí.

use glam::{DVec2, DVec3};
use sumi_file::data::{LiftData, StairData};
use sumi_file::{ElementData, Entity};

use crate::walls::TOL;

#[derive(Debug, Default)]
pub struct Holes {
    /// Conductos: de y a y, cuatro esquinas (x, z)
    ducts: Vec<(f64, f64, Vec<DVec2>)>,
    /// Escaleras: la altura a la que llegan, su contorno
    stairs: Vec<(f64, Vec<DVec2>)>,
    /// Ascensores: las losas de y a y (el tope menos el recorrido libre), el interior del pozo, y hasta los ejes de sus muros
    lifts: Vec<(f64, f64, Vec<DVec2>, Vec<DVec2>)>,
    /// Conductos de aire: su eje y tamaño a lo ancho (ancho, alto)
    air: Vec<(Vec<DVec3>, f64, f64)>,
}

/// La holgura alrededor del hueco de un conducto de aire (`AirDucts.Clear`).
const AIR_CLEAR: f64 = 0.01;

impl Holes {
    pub fn new(entities: &[Entity]) -> Self {
        let mut h = Holes::default();
        for e in entities {
            if !e.visible {
                continue;
            }
            let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
            match e.element() {
                Some(ElementData::Duct(d)) if pts.len() >= 2 => h.ducts.push((
                    pts[0].y.min(pts[1].y),
                    pts[0].y.max(pts[1].y),
                    rect_corners(pts[0].x, pts[0].z, d.width, d.depth, d.rotation),
                )),
                Some(ElementData::Stair(d)) if !pts.is_empty() => {
                    let f = stair_outline(pts[0], &d);
                    if f.len() >= 3 {
                        h.stairs.push((pts[0].y + d.height, f));
                    }
                }
                Some(ElementData::AirDuct(d)) if pts.len() >= 2 => {
                    let hh = if d.shape == "round" { d.width } else { d.height };
                    h.air.push((pts.clone(), d.width, hh));
                }
                Some(ElementData::Lift(d)) if pts.len() >= 2 => {
                    h.lifts.push((pts[0].y, pts[1].y - d.overhead, lift_shaft(pts[0], &d, 0.0), lift_shaft(pts[0], &d, d.wall / 2.0)));
                }
                _ => {}
            }
        }
        h
    }

    /// Los huecos de una losa con estas esquinas, todos a una altura; ninguno para una inclinada.
    pub fn of_slab(&self, quad: &[DVec3]) -> Vec<Vec<DVec2>> {
        self.of_slab_by_kind(quad).into_iter().flat_map(|(_, f)| f).collect()
    }

    /// Lo mismo que (clase, huecos) con clase 0 conductos, 3 conductos de aire, 1 escaleras, 2 ascensores, en ese orden
    /// (`Plumbing.HolesSign`).
    pub fn of_slab_by_kind(&self, quad: &[DVec3]) -> Vec<(u8, Vec<Vec<DVec2>>)> {
        self.of_slab_kinds(quad, false)
    }

    /// Los huecos que hacen los conductos de aire en un muro de a a b (`AirDucts.WallHoles`): desde, hasta a lo largo,
    /// base, tope sobre su base.
    pub fn of_wall(&self, a: DVec3, b: DVec3) -> Vec<(f64, f64, f64, f64)> {
        let mut out = Vec::new();
        let len = DVec2::new(b.x - a.x, b.z - a.z).length();
        if len < 1e-9 {
            return out;
        }
        let u = DVec2::new(b.x - a.x, b.z - a.z) / len;
        let (c, d) = (DVec2::new(a.x, a.z), DVec2::new(a.x, a.z) + u * len);
        for (path, w, h) in &self.air {
            for s in path.windows(2) {
                let (p, q) = (s[0], s[1]);
                let r = DVec2::new(q.x - p.x, q.z - p.z);
                let l = r.length();
                if l < 1e-6 {
                    continue;
                }
                let sv = d - c;
                let den = r.perp_dot(sv);
                if den.abs() < 1e-9 {
                    continue;
                }
                let pc = c - DVec2::new(p.x, p.z);
                let (t, k) = (pc.perp_dot(sv) / den, pc.perp_dot(r) / den);
                if !(-1e-6..=1.0 + 1e-6).contains(&t) || !(-1e-6..=1.0 + 1e-6).contains(&k) {
                    continue;
                }
                let sin = (r.perp_dot(u) / l).abs();
                if sin < 0.05 {
                    continue; // along the wall: it doesn't cross it
                }
                let along = k * len;
                let y = p.y + (q.y - p.y) * t - a.y;
                let hw = w / 2.0 / sin.max(0.2) + AIR_CLEAR;
                let hh = h / 2.0 + AIR_CLEAR;
                if y + hh <= 0.0 {
                    continue;
                }
                out.push(((along - hw).max(0.0), (along + hw).min(len), (y - hh).max(0.0), y + hh));
            }
        }
        out
    }

    /// Los huecos para el cálculo (`Plumbing.SlabHoles(s, ax, True)`): conductos, conductos de aire, escaleras y ascensores
    /// en ese orden, el pozo de un ascensor hasta los ejes de sus muros cuando eso todavía cae dentro de la losa.
    pub fn of_slab_calc(&self, quad: &[DVec3]) -> Vec<Vec<DVec2>> {
        self.of_slab_kinds(quad, true).into_iter().flat_map(|(_, f)| f).collect()
    }

    fn of_slab_kinds(&self, quad: &[DVec3], calc: bool) -> Vec<(u8, Vec<Vec<DVec2>>)> {
        let mut by = vec![(0u8, Vec::new()), (3, Vec::new()), (1, Vec::new()), (2, Vec::new())];
        for f in self.holes_in_as(quad, calc) {
            let k = [0, 2, 3, 1][f.0 as usize];
            by[k].1.push(f.1);
        }
        by
    }

    fn holes_in_as(&self, quad: &[DVec3], calc: bool) -> Vec<(u8, Vec<DVec2>)> {
        let mut out = Vec::new();
        if quad.len() < 4 || quad.iter().any(|p| (p.y - quad[0].y).abs() > TOL) {
            return out;
        }
        let y = quad[0].y;
        let q: Vec<DVec2> = quad[..4].iter().map(|p| DVec2::new(p.x, p.z)).collect();
        for (y0, y1, f) in &self.ducts {
            if y < y0 - TOL || y > y1 + TOL {
                continue;
            }
            if f.iter().all(|p| in_quad(&q, *p)) {
                out.push((0, f.clone()));
            }
        }
        // los conductos de aire que la cruzan (AirDucts.SlabQuads)
        for (path, w, h) in &self.air {
            for s in path.windows(2) {
                let (a, b) = (s[0], s[1]);
                if (b.y - a.y).abs() < 0.05 || (a.y - y) * (b.y - y) > 0.0 {
                    continue;
                }
                let t = (y - a.y) / (b.y - a.y);
                let c = DVec2::new(a.x + (b.x - a.x) * t, a.z + (b.z - a.z) * t);
                let (hw, hh) = (w / 2.0 + AIR_CLEAR, h / 2.0 + AIR_CLEAR);
                let f = vec![
                    c + DVec2::new(-hw, -hh),
                    c + DVec2::new(hw, -hh),
                    c + DVec2::new(hw, hh),
                    c + DVec2::new(-hw, hh),
                ];
                if f.iter().all(|p| in_quad(&q, *p)) {
                    out.push((3, f));
                }
            }
        }
        for (top, f) in &self.stairs {
            if (top - y).abs() <= 0.01 && f.iter().all(|p| in_quad(&q, *p)) {
                out.push((1, f.clone()));
            }
        }
        for (y0, y1, f, axes) in &self.lifts {
            if y < y0 - 0.01 || y > y1 + 0.01 {
                continue;
            }
            if f.iter().all(|p| in_quad(&q, *p)) {
                out.push((2, if calc && axes.iter().all(|p| in_quad(&q, *p)) { axes.clone() } else { f.clone() }));
            }
        }
        out
    }
}

/// El interior del pozo de un ascensor, o agrandado en g por cada lado (`Lifts.Shaft`).
pub fn lift_shaft(p: DVec3, d: &LiftData, g: f64) -> Vec<DVec2> {
    let (ux, uz) = (d.rotation.to_radians().sin(), d.rotation.to_radians().cos());
    let (u, a) = (DVec2::new(ux, uz), DVec2::new(-uz, ux));
    let (w, dp) = (d.width / 2.0 + g, d.depth / 2.0 + g);
    let c = DVec2::new(p.x, p.z);
    vec![c - a * w - u * dp, c + a * w - u * dp, c + a * w + u * dp, c - a * w + u * dp]
}

/// Dentro o en el borde de un cuadrilátero convexo, con cualquier sentido de giro (`Electrical.InSlab`, con un poco de holgura en los bordes).
fn in_quad(q: &[DVec2], p: DVec2) -> bool {
    let (mut pos, mut neg) = (0, 0);
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        let l = (b - a).length().max(1e-12);
        let c = (b - a).perp_dot(p - a) / l;
        if c > 1e-6 {
            pos += 1;
        }
        if c < -1e-6 {
            neg += 1;
        }
    }
    pos == 0 || neg == 0
}

/// `Plumbing.RectCorners`
pub fn rect_corners(cx: f64, cz: f64, w: f64, t: f64, rot: f64) -> Vec<DVec2> {
    let (s, c) = rot.to_radians().sin_cos();
    let (u, n) = (DVec2::new(c, -s), DVec2::new(s, c));
    let (w, t) = (w / 2.0, t / 2.0);
    let o = DVec2::new(cx, cz);
    vec![o - u * w - n * t, o + u * w - n * t, o + u * w + n * t, o - u * w + n * t]
}

const BLONDEL: f64 = 0.63;
const TARGET_RISER: f64 = 0.175;
const MAX_RISER: f64 = 0.18;
const ARC_STEP: f64 = 0.2618;

fn stair_shape(d: &StairData) -> &str {
    match d.shape.as_str() {
        "l" | "L" => "L",
        "u" | "U" => "U",
        "spiral" => "spiral",
        _ => "straight",
    }
}

fn two_flights(d: &StairData) -> bool {
    match stair_shape(d) {
        "L" | "U" => true,
        "straight" => d.split > 0,
        _ => false,
    }
}

/// `Stairs.Count`; con una contrahuella propia, tantos como caben en su altura (un número par para dos tramos)
pub fn stair_count(d: &StairData) -> usize {
    if d.risers > 0 {
        return d.risers.max(2) as usize;
    }
    let h = d.height;
    if d.riser_set > 0.0 {
        let n = (h / d.riser_set).round() as i64;
        return if two_flights(d) { (2 * ((n + 1) / 2)).max(2) as usize } else { n.max(2) as usize };
    }
    if two_flights(d) {
        let mut n = 2 * ((h / TARGET_RISER / 2.0).round() as i64).max(1);
        if h / n as f64 > MAX_RISER + 1e-9 {
            n += 2;
        }
        n as usize
    } else {
        let mut n = ((h / TARGET_RISER).round() as i64).max(2);
        if h / n as f64 > MAX_RISER + 1e-9 {
            n += 1;
        }
        n as usize
    }
}

/// La huella de cada escalón: la propia, si no la 2R + H = 0,63 de Blondel desde su altura y n contrahuellas.
pub fn stair_tread(d: &StairData, n: usize) -> f64 {
    if d.tread_set > 0.0 {
        d.tread_set
    } else {
        BLONDEL - 2.0 * d.height / n.max(1) as f64
    }
}

/// `Stairs.Outline`: lo que ocupa en planta (x, z).
/// El contorno de la abertura de una escalera en planta (`Stairs.Outline`)
pub fn stair_outline_pub(p: DVec3, d: &StairData) -> Vec<DVec2> {
    stair_outline(p, d)
}

fn stair_outline(p: DVec3, d: &StairData) -> Vec<DVec2> {
    let w = d.width;
    let n = stair_count(d);
    let t = stair_tread(d, n);
    let n1 = if two_flights(d) { (n / 2).max(1) } else { n };
    let n2 = n - n1;
    let (ux, uz) = (d.rotation.to_radians().sin(), d.rotation.to_radians().cos());
    let sign = if d.turn.eq_ignore_ascii_case("left") { -1.0 } else { 1.0 };
    let (u, r) = (DVec2::new(ux, uz), DVec2::new(-uz * sign, ux * sign));
    let o = DVec2::new(p.x, p.z);
    let pt = |c: f64, s: f64| o + r * c + u * s;
    let quad = |c0: f64, c1: f64, s0: f64, s1: f64| vec![pt(c0, s0), pt(c1, s0), pt(c1, s1), pt(c0, s1)];
    let l = if stair_shape(d) == "L" || d.landing <= 0.0 {
        w
    } else {
        d.landing
    };
    let mut s1 = (n1 as f64 - 1.0) * t;
    match stair_shape(d) {
        "straight" => {
            if n2 > 0 {
                s1 += l + (n2 as f64 - 1.0) * t;
            }
            quad(-w / 2.0, w / 2.0, 0.0, s1)
        }
        "U" => quad(-w / 2.0, 1.5 * w + d.gap, 0.0, s1 + l),
        "L" => vec![
            pt(-w / 2.0, 0.0),
            pt(w / 2.0, 0.0),
            pt(w / 2.0, s1),
            pt(w / 2.0 + (n2 as f64 - 1.0) * t, s1),
            pt(w / 2.0 + (n2 as f64 - 1.0) * t, s1 + w),
            pt(-w / 2.0, s1 + w),
        ],
        _ => {
            // espiral: el sector que barre, o el círculo entero
            let fin = d.radius;
            let c = o + r * (fin + w / 2.0);
            let rr = fin + w / 2.0;
            let total = if rr > 0.0 { (n as f64 - 1.0) * t / rr } else { 0.0 };
            let around = |rad: f64, a: f64| c + (-r * a.cos() + u * a.sin()) * rad;
            if total >= 2.0 * std::f64::consts::PI - 1e-6 {
                let k = (2.0 * std::f64::consts::PI / ARC_STEP).ceil() as usize;
                return (0..k)
                    .map(|i| around(fin + w, 2.0 * std::f64::consts::PI * i as f64 / k as f64))
                    .collect();
            }
            let k = ((total / ARC_STEP).ceil() as usize).max(1);
            let mut f: Vec<DVec2> = (0..=k).map(|i| around(fin + w, total * i as f64 / k as f64)).collect();
            if fin > 1e-6 {
                f.extend((0..=k).rev().map(|i| around(fin, total * i as f64 / k as f64)));
            } else {
                f.push(c);
            }
            f
        }
    }
}

/// Sobre qué se apoya una escalera en planta, pieza por pieza (`Stairs.Footprint` desde `Pieces`): el cuadrilátero de cada
/// tramo, cada descanso, las cuñas de una espiral.
pub fn stair_footprint(p: DVec3, d: &StairData) -> Vec<Vec<DVec2>> {
    let w = d.width;
    let n = stair_count(d);
    let t = stair_tread(d, n);
    let n1 = if two_flights(d) { (n / 2).max(1) } else { n };
    let n2 = n - n1;
    let (ux, uz) = (d.rotation.to_radians().sin(), d.rotation.to_radians().cos());
    let sign = if d.turn.eq_ignore_ascii_case("left") { -1.0 } else { 1.0 };
    let (u, r) = (DVec2::new(ux, uz), DVec2::new(-uz * sign, ux * sign));
    let o = DVec2::new(p.x, p.z);
    let l = if stair_shape(d) == "L" || d.landing <= 0.0 { w } else { d.landing };
    let run1 = (n1 as f64 - 1.0) * t;
    // Quad(s, u, r, c0, c1, s0, s1)
    let quad = |s: DVec2, u: DVec2, r: DVec2, c0: f64, c1: f64, s0: f64, s1: f64| {
        vec![s + r * c0 + u * s0, s + r * c1 + u * s0, s + r * c1 + u * s1, s + r * c0 + u * s1]
    };
    // FlightQuad: a lo ancho, a lo largo de sus n - 1 huellas; su propia derecha es (-dz, dx)
    let flight = |s: DVec2, dir: DVec2, k: usize| {
        let rr = DVec2::new(-dir.y, dir.x);
        quad(s, dir, rr, -w / 2.0, w / 2.0, 0.0, (k as f64 - 1.0) * t)
    };
    let s1 = o + u * run1;
    match stair_shape(d) {
        "spiral" => {
            let fin = d.radius;
            let c = o + r * (fin + w / 2.0);
            let rr = fin + w / 2.0;
            let total = if rr > 0.0 { (n as f64 - 1.0) * t / rr } else { 0.0 };
            if n < 2 || total <= 0.0 {
                return vec![];
            }
            let around = |rad: f64, a: f64| c + (-r * a.cos() + u * a.sin()) * rad;
            let fa = total / (n as f64 - 1.0);
            (1..n)
                .map(|k| {
                    let (a0, a1) = ((k - 1) as f64 * fa, k as f64 * fa);
                    let m = (((a1 - a0) / ARC_STEP).ceil() as usize).max(1);
                    let mut f: Vec<DVec2> = (0..=m).map(|i| around(fin + w, a0 + (a1 - a0) * i as f64 / m as f64)).collect();
                    if fin > 1e-6 {
                        f.extend((0..=m).rev().map(|i| around(fin, a0 + (a1 - a0) * i as f64 / m as f64)));
                    } else {
                        f.push(c);
                    }
                    f
                })
                .collect()
        }
        "straight" if n2 > 0 => vec![
            flight(o, u, n1),
            quad(s1, u, r, -w / 2.0, w / 2.0, 0.0, l),
            flight(s1 + u * l, u, n2),
        ],
        "straight" => vec![flight(o, u, n1)],
        "L" => vec![
            flight(o, u, n1),
            quad(s1, u, r, -w / 2.0, w / 2.0, 0.0, w),
            flight(s1 + u * (w / 2.0) + r * (w / 2.0), r, n2),
        ],
        _ => vec![
            flight(o, u, n1),
            quad(s1, u, r, -w / 2.0, 1.5 * w + d.gap, 0.0, l),
            flight(s1 + r * (w + d.gap), -u, n2),
        ],
    }
}
