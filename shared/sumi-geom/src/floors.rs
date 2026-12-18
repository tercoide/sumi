//! Los pisos sobre las losas (`FloorLayers`): el tipo de piso de una losa apila un acabado arriba y uno abajo. Cada capa es
//! la losa menos lo que se apoya en ella o la atraviesa: los muros de mampostería cortan toda capa superior, los otros
//! muros (bastidores, paneles) sólo las capas sobre el contrapiso (mortero, membrana, aislación), que corren bajo ellos; los
//! conductos, escaleras y pozos de ascensor cortan las capas de ambos lados (`WallRects`, `Plumbing.FloorRects`, `Pieces`,
//! `Boundary`).

use glam::{DVec2, DVec3};
use sumi_file::data::SlabData;
use sumi_file::{ElementData, Entity};

use crate::builder::Geo;
use crate::walls::TOL;
use crate::Ctx;

/// Lo que corta los pisos: (altura, 1 muro de mampostería / 0 otro muro / 2 un vacío, sus cuatro esquinas x, z).
#[derive(Debug, Default)]
pub struct FloorRects {
    pub list: Vec<(f64, u8, Vec<DVec2>)>,
}

impl FloorRects {
    /// Los muros (en el orden del Modelo), luego los conductos en cada nivel que cruzan, las huellas de las escaleras en
    /// su llegada y los pozos de ascensor (hasta sus muros) en cada parada.
    pub fn new(ctx: &Ctx, entities: &[Entity]) -> Self {
        let mut list = Vec::new();
        let mut ducts = Vec::new();
        let mut stairs = Vec::new();
        let mut lifts = Vec::new();
        for e in entities {
            if !e.visible {
                continue;
            }
            let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
            match e.element() {
                Some(ElementData::Wall(d)) if pts.len() >= 2 => {
                    if let Some(r) = wall_rect(ctx, &e.id, &pts, &d) {
                        list.push(r);
                    }
                }
                Some(ElementData::Duct(d)) if pts.len() >= 2 => {
                    let (y0, y1) = (pts[0].y.min(pts[pts.len() - 1].y), pts[0].y.max(pts[pts.len() - 1].y));
                    let f = crate::holes::rect_corners(pts[0].x, pts[0].z, d.width, d.depth, d.rotation);
                    for l in &ctx.levels {
                        if l.elevation >= y0 - TOL && l.elevation <= y1 + TOL {
                            ducts.push((l.elevation, 2, f.clone()));
                        }
                    }
                }
                Some(ElementData::Stair(d)) if !pts.is_empty() => {
                    for f in crate::holes::stair_footprint(pts[0], &d) {
                        let f = if f.len() == 4 {
                            f
                        } else {
                            let (lo, hi) = f.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                            vec![lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)]
                        };
                        stairs.push((pts[0].y + d.height, 2, f));
                    }
                }
                Some(ElementData::Lift(d)) if pts.len() >= 2 => {
                    let (Some(b), Some(t)) = (ctx.level_named(&d.bottom), ctx.level_named(&d.top)) else {
                        continue;
                    };
                    let (y0, y1) = (b.elevation, t.elevation);
                    let f = crate::holes::lift_shaft(pts[0], &d, d.wall);
                    for l in &ctx.levels {
                        if l.elevation >= y0 - 0.001 && l.elevation <= y1 + 0.001 {
                            lifts.push((l.elevation, 2, f.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        list.extend(ducts);
        list.extend(stairs);
        list.extend(lifts);
        FloorRects { list }
    }

    /// Los rectángulos a la altura y (en el orden de `RectsSign`).
    pub fn at(&self, y: f64) -> impl Iterator<Item = &(f64, u8, Vec<DVec2>)> {
        self.list.iter().filter(move |r| (r.0 - y).abs() <= TOL)
    }
}

/// `FloorLayers.WallRect`: la banda que cubre el muro, todo su espesor, de su primera pieza a su última.
pub fn wall_rect(ctx: &Ctx, id: &str, pts: &[DVec3], d: &sumi_file::data::WallData) -> Option<(f64, u8, Vec<DVec2>)> {
    let t = ctx.wall_types.iter().find(|t| t.name == d.type_name)?;
    let (core, side_a, side_b) = crate::walls::type_thickness(ctx, &d.type_name)?;
    let a = crate::walls::analyze(ctx, id, pts[0], pts[1], d);
    let (first, last) = (a.pieces.first()?, a.pieces.last()?);
    let (s0, s1) = (first.0, last.1);
    let u = DVec2::new(pts[1].x - pts[0].x, pts[1].z - pts[0].z).normalize();
    let n = DVec2::new(-u.y, u.x);
    let (n0, n1) = (-core / 2.0 - side_b, core / 2.0 + side_a);
    let o = DVec2::new(pts[0].x, pts[0].z);
    let p = |s: f64, k: f64| o + u * s + n * k;
    Some((
        pts[0].y,
        u8::from(t.kind == "bricks"),
        vec![p(s0, n0), p(s1, n0), p(s1, n1), p(s0, n1)],
    ))
}

/// Las áreas de una losa para el cómputo (`FloorLayers.Stats`): la propia, lo que cubre el contrapiso (menos muros de
/// ladrillo, conductos, escaleras) y lo que cubre el acabado (menos todos los muros).
pub fn stats(ctx: &Ctx, quad: &[DVec3]) -> (f64, f64, f64) {
    if quad.len() < 4 {
        return (0.0, 0.0, 0.0);
    }
    let n = (quad[2] - quad[0]).cross(quad[3] - quad[1]).normalize_or_zero();
    let n = if n.y < 0.0 { -n } else { n };
    let (u, v) = crate::builder::plane_axes(n);
    let o = quad[0];
    let flat = |p: DVec3| DVec2::new((p - o).dot(u), (p - o).dot(v));
    let q = ccw(quad[..4].iter().map(|p| flat(*p)).collect());
    let level = quad.iter().all(|p| (p.y - o.y).abs() <= TOL);
    let (lo, hi) = quad.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let rects = |which: &dyn Fn(u8) -> bool| -> Vec<Vec<DVec2>> {
        if !level {
            return vec![];
        }
        ctx.floor_rects
            .at(o.y)
            .filter(|r| which(r.1))
            .filter(|r| {
                let (a, b) = r.2.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                !(b.x < lo.x - 0.001 || a.x > hi.x + 0.001 || b.y < lo.z - 0.001 || a.y > hi.z + 0.001)
            })
            .map(|r| ccw(r.2.iter().map(|p| flat(DVec3::new(p.x, o.y, p.y))).collect()))
            .collect()
    };
    let sum = |rs: &[Vec<DVec2>]| pieces(&q, rs).iter().map(|p| area2(p)).sum::<f64>();
    (area2(&q).abs(), sum(&rects(&|f| f != 0)), sum(&rects(&|_| true)))
}

/// El espesor del contrapiso de una losa (`SubfloorOf`): las primeras capas de su acabado superior que son mortero,
/// membrana o aislación.
pub fn subfloor_of(ctx: &Ctx, floor_type: &str) -> f64 {
    let Some((top, _)) = ctx.floor_types.get(floor_type) else {
        return 0.0;
    };
    let names = layers_of(ctx, top);
    names[..subfloor_count(ctx, &names)]
        .iter()
        .filter_map(|n| ctx.coats.get(n))
        .map(|c| c.0)
        .sum()
}

pub fn layers_of(ctx: &Ctx, finish: &str) -> Vec<String> {
    ctx.finishes.get(finish).map(|f| f.layers.clone()).unwrap_or_default()
}

pub fn subfloor_count(ctx: &Ctx, names: &[String]) -> usize {
    names
        .iter()
        .position(|n| {
            !ctx.coat_kinds
                .get(n)
                .is_some_and(|k| matches!(k.as_str(), "screed" | "membrane" | "insulation"))
        })
        .unwrap_or(names.len())
}

/// Las capas de piso sobre una losa (`FloorLayers.AddTo`): sus esquinas, la normal, y dónde están sus caras superior e
/// inferior a lo largo de ella desde las esquinas.
pub fn add(ctx: &Ctx, g: &mut Geo, quad: &[DVec3], n: DVec3, d: &SlabData, top: f64, bottom: f64) {
    let Some((ftop, fbottom)) = ctx.floor_types.get(&d.floor_type) else {
        return;
    };
    let (u, v) = crate::builder::plane_axes(n);
    let o = quad[0];
    let flat = |p: DVec3| DVec2::new((p - o).dot(u), (p - o).dot(v));
    let q = ccw(quad[..4].iter().map(|p| flat(*p)).collect());
    let level = quad.iter().all(|p| (p.y - o.y).abs() <= TOL);
    // RectsFor: sólo en una losa a nivel, y sólo los cercanos a su caja
    let (lo, hi) = quad.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let rects = |which: &dyn Fn(u8) -> bool| -> Vec<Vec<DVec2>> {
        if !level {
            return vec![];
        }
        ctx.floor_rects
            .at(o.y)
            .filter(|r| which(r.1))
            .filter(|r| {
                let (a, b) = r.2.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
                !(b.x < lo.x - 0.001 || a.x > hi.x + 0.001 || b.y < lo.z - 0.001 || a.y > hi.z + 0.001)
            })
            .map(|r| ccw(r.2.iter().map(|p| flat(DVec3::new(p.x, o.y, p.y))).collect()))
            .collect()
    };
    // el contrapiso se detiene en lo que no es un muro con bastidor: muros de ladrillo, conductos, escaleras (`RectsFor` bOnlyBricks omite la marca 0)
    let bricks = rects(&|f| f != 0);
    let every = rects(&|_| true);
    let voids = rects(&|f| f == 2);
    let at = |p: DVec2, h: f64| o + u * p.x + v * p.y + n * h;
    let names = layers_of(ctx, ftop);
    let nsub = subfloor_count(ctx, &names);
    let mut h = top;
    for (i, name) in names.iter().enumerate() {
        let Some(&(t, colour)) = ctx.coats.get(name) else { continue };
        if t <= 0.0 {
            continue;
        }
        g.tex = ctx.coat_tex(name);
        solid(g, &q, if i < nsub { &bricks } else { &every }, h, h + t, colour, &at);
        h += t;
    }
    let mut h = bottom;
    for name in layers_of(ctx, fbottom) {
        let Some(&(t, colour)) = ctx.coats.get(&name) else { continue };
        if t <= 0.0 {
            continue;
        }
        g.tex = ctx.coat_tex(&name);
        solid(g, &q, &voids, h - t, h, colour, &at);
        h -= t;
    }
}

/// Una capa de h0 a h1: las caras de sus piezas y los lados de su contorno (`AddSolid`).
fn solid(g: &mut Geo, q: &[DVec2], rects: &[Vec<DVec2>], h0: f64, h1: f64, c: [f32; 4], at: &dyn Fn(DVec2, f64) -> DVec3) {
    for p in pieces(q, rects) {
        for i in 1..p.len().saturating_sub(1) {
            g.tri(at(p[0], h1), at(p[i], h1), at(p[i + 1], h1), c);
            g.tri(at(p[0], h0), at(p[i + 1], h0), at(p[i], h0), c);
        }
    }
    let edge = [0.12, 0.12, 0.12, 1.0];
    for (a, b) in boundary(q, rects) {
        g.quad(at(a, h0), at(b, h0), at(b, h1), at(a, h1), c);
        g.line(at(a, h0), at(b, h0), edge);
        g.line(at(a, h1), at(b, h1), edge);
        g.line(at(a, h0), at(a, h1), edge);
    }
}

pub fn area2(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

pub fn ccw(mut p: Vec<DVec2>) -> Vec<DVec2> {
    if area2(&p) < 0.0 {
        p.reverse();
    }
    p
}

/// Qué de p queda a la izquierda de a-b (o a su derecha).
fn clip_half(p: &[DVec2], a: DVec2, b: DVec2, left: bool) -> Vec<DVec2> {
    let mut r = Vec::new();
    let n = p.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let mut si = (b - a).perp_dot(p[i] - a);
        let mut sj = (b - a).perp_dot(p[j] - a);
        if !left {
            si = -si;
            sj = -sj;
        }
        if si >= 0.0 {
            r.push(p[i]);
        }
        if (si > 0.0 && sj < 0.0) || (si < 0.0 && sj > 0.0) {
            let t = si / (si - sj);
            r.push(p[i] + (p[j] - p[i]) * t);
        }
    }
    r
}

/// p (convexo) menos el convexo q: piezas convexas.
pub fn subtract(p: &[DVec2], q: &[DVec2]) -> Vec<Vec<DVec2>> {
    let mut a = Vec::new();
    let mut cur = p.to_vec();
    let n = q.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let out = clip_half(&cur, q[i], q[j], false);
        cur = clip_half(&cur, q[i], q[j], true);
        if out.len() >= 3 && area2(&out) > 1e-9 {
            a.push(out);
        }
        if cur.len() < 3 || area2(&cur) <= 1e-9 {
            return vec![p.to_vec()];
        }
    }
    a
}

pub fn pieces(q: &[DVec2], rects: &[Vec<DVec2>]) -> Vec<Vec<DVec2>> {
    let mut a = vec![q.to_vec()];
    for r in rects {
        a = a.iter().flat_map(|p| subtract(p, r)).collect();
    }
    a
}

/// La parte [t0, t1] de a-b dentro de un convexo antihorario q.
fn in_convex(a: DVec2, b: DVec2, q: &[DVec2]) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let n = q.len();
    for i in 0..n {
        let e = q[(i + 1) % n] - q[i];
        let d0 = e.perp_dot(a - q[i]);
        let dd = e.perp_dot(b - a);
        if dd.abs() <= 1e-12 {
            if d0 < -1e-9 {
                return None;
            }
            continue;
        }
        if dd > 0.0 {
            t0 = t0.max(-d0 / dd);
        } else {
            t1 = t1.min(-d0 / dd);
        }
    }
    (t1 - t0 > 1e-9).then_some((t0, t1))
}

fn without(f: &[(f64, f64)], t0: f64, t1: f64) -> Vec<(f64, f64)> {
    let mut r = Vec::new();
    for &(a, b) in f {
        if b <= t0 || a >= t1 {
            r.push((a, b));
        } else {
            if a < t0 {
                r.push((a, t0));
            }
            if b > t1 {
                r.push((t1, b));
            }
        }
    }
    r
}

/// Si hay losa justo a la izquierda del punto t de a-b.
fn has_material(a: DVec2, b: DVec2, t: f64, q: &[DVec2]) -> bool {
    let l = (b - a).length();
    if l <= 0.0 {
        return false;
    }
    let p = a + (b - a) * t + DVec2::new(-(b.y - a.y), b.x - a.x) / l * 1e-5;
    let n = q.len();
    (0..n).all(|i| (q[(i + 1) % n] - q[i]).perp_dot(p - q[i]) > 0.0)
}

/// El contorno de la capa, con el material a su izquierda (`Boundary`).
fn boundary(q: &[DVec2], rects: &[Vec<DVec2>]) -> Vec<(DVec2, DVec2)> {
    let mut r = Vec::new();
    let n = q.len();
    for i in 0..n {
        let (a, b) = (q[i], q[(i + 1) % n]);
        let mut spans = vec![(0.0, 1.0)];
        for x in rects {
            if let Some((t0, t1)) = in_convex(a, b, x) {
                spans = without(&spans, t0, t1);
            }
        }
        r.extend(spans.iter().map(|(s0, s1)| (a + (b - a) * *s0, a + (b - a) * *s1)));
    }
    for (k, x) in rects.iter().enumerate() {
        let m = x.len();
        for i in 0..m {
            // al revés: el material está fuera del rectángulo
            let (a, b) = (x[(i + 1) % m], x[i]);
            let Some((t0, t1)) = in_convex(a, b, q) else { continue };
            let mut spans = vec![(t0, t1)];
            for (j, y) in rects.iter().enumerate() {
                if j == k {
                    continue;
                }
                if let Some((u0, u1)) = in_convex(a, b, y) {
                    spans = without(&spans, u0, u1);
                }
            }
            for (s0, s1) in spans {
                // un muro justo en el borde de la losa no tiene material de ese lado
                if !has_material(a, b, (s0 + s1) / 2.0, q) {
                    continue;
                }
                r.push((a + (b - a) * s0, a + (b - a) * s1));
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_around_a_wall() {
        let q = vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(4.0, 0.0),
            DVec2::new(4.0, 4.0),
            DVec2::new(0.0, 4.0),
        ];
        // un muro cruzando por el medio, de 0,2 de espesor
        let w = vec![
            DVec2::new(-1.0, 1.9),
            DVec2::new(5.0, 1.9),
            DVec2::new(5.0, 2.1),
            DVec2::new(-1.0, 2.1),
        ];
        let a: f64 = pieces(&q, std::slice::from_ref(&w)).iter().map(|p| area2(p)).sum();
        assert!((a - (16.0 - 0.8)).abs() < 1e-9, "{a}");
        // el contorno: los lados de la losa menos el muro, y las dos caras largas del muro
        let len: f64 = boundary(&q, &[w]).iter().map(|(a, b)| (*b - *a).length()).sum();
        assert!((len - (16.0 - 0.4 + 8.0)).abs() < 1e-9, "{len}");
    }
}
