//! El terreno y sus movimientos de suelo (`Tin.class`, `Terrain.module`): el suelo relevado como un TIN (Delaunay sobre sus
//! puntos en planta) y el informe que muestra la pestaña Terreno: desbroce, nivelación, desmonte y terraplén hasta la
//! plataforma, subsuelo, pozos de zapatas, zanjas de zapatas corridas, relleno, excedente y su transporte. Los volúmenes son
//! exactos por triángulo, recortados a cada zona (convexa, antihoraria en x, z).

use glam::{DVec2, DVec3};
use sumi_file::data::ElementData;
use sumi_file::Entity;

use crate::{Ctx, Item};

/// Puntos más cerca que esto en planta son uno (el primero), m
const MERGE: f64 = 0.001;

/// El suelo: puntos (x, cota, z) y triángulos.
pub struct Tin {
    pub p: Vec<DVec3>,
    pub tris: Vec<[usize; 3]>,
}

fn area2(p: &[DVec2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i].perp_dot(p[(i + 1) % n])).sum::<f64>() / 2.0
}

fn ccw(mut p: Vec<DVec2>) -> Vec<DVec2> {
    if area2(&p) < 0.0 {
        p.reverse();
    }
    p
}

/// Qué de p queda a la izquierda de a->b (`FloorLayers.ClipHalf`).
fn clip_half(p: &[DVec2], a: DVec2, b: DVec2) -> Vec<DVec2> {
    let n = p.len();
    let mut r = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let si = (b - a).perp_dot(p[i] - a);
        let sj = (b - a).perp_dot(p[j] - a);
        if si >= 0.0 {
            r.push(p[i]);
        }
        if (si > 0.0 && sj < 0.0) || (si < 0.0 && sj > 0.0) {
            r.push(p[i] + (p[j] - p[i]) * (si / (si - sj)));
        }
    }
    r
}

/// Qué de p cumple a x + b z + c >= 0 (positivo) o <= 0 (`Tin.ClipLinear`).
fn clip_linear(p: &[DVec2], k: [f64; 3], positive: bool) -> Vec<DVec2> {
    let n = p.len();
    let mut r = Vec::new();
    let s = |q: DVec2| {
        let v = k[0] * q.x + k[1] * q.y + k[2];
        if positive { v } else { -v }
    };
    for i in 0..n {
        let j = (i + 1) % n;
        let (si, sj) = (s(p[i]), s(p[j]));
        if si >= 0.0 {
            r.push(p[i]);
        }
        if (si > 0.0 && sj < 0.0) || (si < 0.0 && sj > 0.0) {
            r.push(p[i] + (p[j] - p[i]) * (si / (si - sj)));
        }
    }
    r
}

fn centroid(p: &[DVec2]) -> DVec2 {
    let n = p.len();
    let (mut a, mut c) = (0.0, DVec2::ZERO);
    for i in 0..n {
        let j = (i + 1) % n;
        let cr = p[i].perp_dot(p[j]);
        a += cr;
        c += (p[i] + p[j]) * cr;
    }
    if a.abs() < 1e-15 {
        return p[0];
    }
    c / (3.0 * a)
}

impl Tin {
    /// `Tin.Build`
    pub fn new(points: &[DVec3]) -> Tin {
        let mut seen = std::collections::HashSet::new();
        let p: Vec<DVec3> = points
            .iter()
            .filter(|q| seen.insert(((q.x / MERGE).round() as i64, (q.z / MERGE).round() as i64)))
            .copied()
            .collect();
        let coords: Vec<delaunator::Point> = p.iter().map(|q| delaunator::Point { x: q.x, y: q.z }).collect();
        let t = delaunator::triangulate(&coords);
        let tris = t.triangles.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        Tin { p, tris }
    }

    fn plan(&self, i: usize) -> DVec2 {
        DVec2::new(self.p[i].x, self.p[i].z)
    }

    /// El plano del triángulo: cota = k0 x + k1 z + k2 (`PlaneOf`); None si es plano en planta.
    fn plane(&self, t: &[usize; 3]) -> Option<[f64; 3]> {
        let (a, b, c) = (self.p[t[0]], self.p[t[1]], self.p[t[2]]);
        let d = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
        if d.abs() < 1e-12 {
            return None;
        }
        let ka = ((b.y - a.y) * (c.z - a.z) - (c.y - a.y) * (b.z - a.z)) / d;
        let kb = ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) / d;
        Some([ka, kb, a.y - ka * a.x - kb * a.z])
    }

    pub fn area(&self) -> f64 {
        self.tris.iter().map(|t| area2(&[self.plan(t[0]), self.plan(t[1]), self.plan(t[2])]).abs()).sum()
    }

    /// La más baja y la más alta
    pub fn range(&self) -> (f64, f64) {
        self.p.iter().fold((f64::MAX, f64::MIN), |(a, b), q| (a.min(q.y), b.max(q.y)))
    }

    /// La cota en (x, z), None fuera
    pub fn elevation_at(&self, x: f64, z: f64) -> Option<f64> {
        let q = DVec2::new(x, z);
        for t in &self.tris {
            let (a, b, c) = (self.plan(t[0]), self.plan(t[1]), self.plan(t[2]));
            let d = (b - a).perp_dot(c - a);
            if d.abs() < 1e-12 {
                continue;
            }
            let u = (q - a).perp_dot(c - a) / d;
            let v = (b - a).perp_dot(q - a) / d;
            if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                continue;
            }
            let k = self.plane(t)?;
            return Some(k[0] * x + k[1] * z + k[2]);
        }
        None
    }

    /// `Tin.Volume`: sobre la zona, con `above` lo que está sobre `bottom` hasta el suelo, sin pasar `cap` (excavando);
    /// si no, lo que falta del suelo hasta `bottom` (rellenando). (volumen, el área de la zona que cubre el TIN)
    pub fn volume(&self, zone: &[DVec2], bottom: f64, cap: f64, above: bool) -> (f64, f64) {
        if zone.len() < 3 {
            return (0.0, 0.0);
        }
        let (lo, hi) = zone.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let (mut vol, mut area) = (0.0, 0.0);
        let integral = |p: &[DVec2], k: [f64; 3], r: f64, sign: f64| -> f64 {
            if p.len() < 3 {
                return 0.0;
            }
            let a = area2(p).abs();
            if a <= 1e-12 {
                return 0.0;
            }
            let c = centroid(p);
            (a * sign * (k[0] * c.x + k[1] * c.y + k[2] - r)).max(0.0)
        };
        for t in &self.tris {
            let tri = [self.plan(t[0]), self.plan(t[1]), self.plan(t[2])];
            let (tlo, thi) = tri.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
            if thi.x < lo.x || tlo.x > hi.x || thi.y < lo.y || tlo.y > hi.y {
                continue;
            }
            let Some(k) = self.plane(t) else { continue };
            let mut piece = ccw(tri.to_vec());
            let n = zone.len();
            for i in 0..n {
                piece = clip_half(&piece, zone[i], zone[(i + 1) % n]);
                if piece.len() < 3 {
                    break;
                }
            }
            if piece.len() < 3 {
                continue;
            }
            let a = area2(&piece);
            if a <= 1e-12 {
                continue;
            }
            area += a;
            if above {
                let part = clip_linear(&piece, [k[0], k[1], k[2] - cap], false);
                let part = clip_linear(&part, [k[0], k[1], k[2] - bottom], true);
                vol += integral(&part, k, bottom, 1.0);
                if cap > bottom {
                    let part = clip_linear(&piece, [k[0], k[1], k[2] - cap - 1e-12], true);
                    vol += area2(&part).abs() * (cap - bottom);
                }
            } else {
                let part = clip_linear(&piece, [k[0], k[1], k[2] - bottom], false);
                vol += integral(&part, k, bottom, -1.0);
            }
        }
        (vol, area)
    }
}

/// El pozo de una zapata o la zanja de una zapata corrida (`Terrain.Pits`).
#[derive(Debug, Clone)]
pub struct Pit {
    pub footing: String,
    pub trench: bool,
    pub corners: Vec<DVec2>,
    pub bottom: f64,
    /// Desde dónde se excava: la plataforma, o el fondo del subsuelo
    pub cap: f64,
    pub volume: f64,
    /// El plinto (o la corrida) bajo la tapa, y la columna (o muro) bajo él
    pub pad: f64,
    pub column: f64,
    pub backfill: f64,
    /// Cuánto de él está sobre el TIN (0..1)
    pub covered: f64,
}

/// `Terrain.Report`
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub terrain: String,
    pub points: usize,
    pub triangles: usize,
    pub area: f64,
    pub lowest: f64,
    pub highest: f64,
    pub plot: String,
    pub auto: bool,
    pub platform: Option<f64>,
    pub margin: f64,
    pub site_margin: f64,
    pub contour: f64,
    pub swell: f64,
    pub work_area: f64,
    pub footprint: f64,
    pub cut: f64,
    pub fill: f64,
    pub basement: f64,
    pub pits: f64,
    pub trenches: f64,
    pub backfill: f64,
    pub surplus: f64,
    pub haul: f64,
    pub pit_list: Vec<Pit>,
    pub point_list: Vec<DVec3>,
    pub warnings: Vec<String>,
}

/// Los niveles por cota; el ancla: el primero que no es subterráneo (`AnchorLevel`).
fn anchor(ctx: &Ctx) -> Option<f64> {
    let tol = 0.001;
    ctx.levels.iter().map(|l| l.elevation).find(|&e| e >= -tol).or_else(|| ctx.levels.last().map(|l| l.elevation))
}

fn slabs_at(ents: &[Entity], y: f64) -> Vec<(&Entity, sumi_file::data::SlabData)> {
    ents.iter()
        .filter_map(|e| match e.element() {
            Some(ElementData::Slab(d)) if e.pts.len() >= 12 && (e.pts[1] - y).abs() < 0.01 => Some((e, d)),
            _ => None,
        })
        .collect()
}

fn underside(e: &Entity, d: &sumi_file::data::SlabData) -> f64 {
    e.pts[1] - if d.hang != 0 { d.thickness } else { d.thickness / 2.0 }
}

fn quad(e: &Entity) -> Vec<DVec2> {
    ccw((0..4).map(|i| DVec2::new(e.pts[i * 3], e.pts[i * 3 + 2])).collect())
}

fn inside(q: &[DVec2], p: DVec2) -> bool {
    let n = q.len();
    (0..n).all(|i| (q[(i + 1) % n] - q[i]).perp_dot(p - q[i]) >= -1e-9)
}

/// Agrandado g por cada lado (las cuatro esquinas de un rectángulo en orden)
fn grown(q: &[DVec2], g: f64) -> Vec<DVec2> {
    let (u, v) = (q[1] - q[0], q[3] - q[0]);
    if u.length() <= 0.0 || v.length() <= 0.0 {
        return q.to_vec();
    }
    let (u, v) = (u.normalize() * g, v.normalize() * g);
    vec![q[0] - u - v, q[1] + u - v, q[2] + u + v, q[3] - u + v]
}

/// Los movimientos de suelo del terreno del Modelo (None: sin terreno).
pub fn report(ctx: &Ctx, ents: &[Entity], items: &[Item]) -> Option<Report> {
    let (te, td) = ents.iter().find_map(|e| match e.element() {
        Some(ElementData::Terrain(d)) => Some((e, d)),
        _ => None,
    })?;
    let pts: Vec<DVec3> = te.points().map(DVec3::from).collect();
    let h = Tin::new(&pts);
    let (lowest, highest) = h.range();
    let mut r = Report {
        terrain: te.id.clone(),
        points: pts.len(),
        triangles: h.tris.len(),
        area: h.area(),
        lowest,
        highest,
        plot: td.plot.clone(),
        auto: td.auto != 0,
        margin: td.margin,
        site_margin: td.site_margin,
        contour: td.contour,
        swell: td.swell,
        point_list: pts.clone(),
        ..Default::default()
    };
    // la plataforma: dada, o bajo las losas del primer nivel sobre el suelo (`Platform`)
    let anchor_y = anchor(ctx);
    r.platform = if td.auto == 0 {
        Some(td.platform)
    } else {
        anchor_y.map(|y| slabs_at(ents, y).iter().map(|(e, d)| underside(e, d)).fold(f64::MAX, f64::min)).map(|f| if f < 1e299 { f } else { anchor_y.unwrap() })
    };
    if h.tris.is_empty() {
        r.warnings.push("The terrain needs at least three survey points that are not in a line".into());
    }
    // el subsuelo: las losas del nivel más bajo cuando es subterráneo
    let basements: Vec<(Vec<DVec2>, f64)> = match (ctx.levels.first(), anchor_y) {
        (Some(l0), Some(a)) if (l0.elevation - a).abs() > 1e-9 => slabs_at(ents, l0.elevation).iter().map(|(e, d)| (quad(e), underside(e, d))).collect(),
        _ => vec![],
    };
    // donde se desbroza el sitio: la parcela, o la caja del edificio más el margen del sitio (`WorkArea`)
    let plot: Option<Vec<Vec<DVec2>>> = ents.iter().find(|e| e.id == td.plot && td.plot != "none").and_then(|pl| {
        let mut f: Vec<DVec2> = pl.points().map(|p| DVec2::new(p[0], p[2])).collect();
        if f.len() >= 2 && f[0].distance(f[f.len() - 1]) < 1e-9 {
            f.pop();
        }
        if f.len() < 3 {
            return None;
        }
        let (flat, tris) = crate::builder::triangulate(&f, &[]);
        Some(tris.iter().map(|t| ccw(vec![flat[t[0]], flat[t[1]], flat[t[2]]])).collect())
    });
    let bbox = items
        .iter()
        .filter(|i| matches!(i.gender.as_str(), "COLUMN" | "BEAM" | "SLAB" | "FOOTING" | "WALL"))
        .fold(None::<(DVec2, DVec2)>, |acc, i| {
            let (a, b) = (DVec2::new(i.lo.x, i.lo.z), DVec2::new(i.hi.x, i.hi.z));
            Some(acc.map_or((a, b), |(x, y)| (x.min(a), y.max(b))))
        });
    let work: Vec<Vec<DVec2>> = plot.unwrap_or_else(|| {
        let g = td.site_margin;
        bbox.map(|(a, b)| vec![vec![DVec2::new(a.x - g, a.y - g), DVec2::new(b.x + g, a.y - g), DVec2::new(b.x + g, b.y + g), DVec2::new(a.x - g, b.y + g)]])
            .unwrap_or_default()
    });
    r.work_area = work.iter().map(|p| area2(p).abs()).sum();
    // lo que ocupa el edificio: las losas del nivel ancla, si no su caja (`Footprint`)
    r.footprint = anchor_y.map(|y| slabs_at(ents, y).iter().map(|(e, _)| area2(&quad(e)).abs()).sum()).unwrap_or(0.0);
    if r.footprint <= 0.0 {
        r.footprint = bbox.map(|(a, b)| (b.x - a.x) * (b.y - a.y)).unwrap_or(0.0);
    }
    let Some(vp) = r.platform else {
        r.warnings.push("There is no platform: no levels and auto on".into());
        return Some(r);
    };
    let mut covered = 0.0;
    for p in &work {
        let (c, a) = h.volume(p, vp, 1e30, true);
        r.cut += c;
        covered += a;
        r.fill += h.volume(p, vp, 0.0, false).0;
    }
    for (q, y) in &basements {
        r.basement += h.volume(q, *y, vp, true).0;
    }
    // los pozos
    let cap_at = |p: DVec2| basements.iter().filter(|(q, _)| inside(q, p)).map(|(_, y)| *y).fold(vp, f64::min);
    let g = td.margin;
    for f in ents {
        let Some(ElementData::Footing(fd)) = f.element() else { continue };
        if f.pts.len() < 3 {
            continue;
        }
        let (s, c) = fd.rotation.to_radians().sin_cos();
        let (ax0, ax1) = (DVec2::new(c, -s), DVec2::new(s, c));
        let pc = DVec3::new(f.pts[0] + fd.dx, f.pts[1] - fd.depth, f.pts[2] + fd.dz);
        let (b, l) = (fd.b / 2.0 + g, fd.l / 2.0 + g);
        let o = DVec2::new(pc.x, pc.z);
        let q = ccw(vec![o - ax0 * b - ax1 * l, o + ax0 * b - ax1 * l, o + ax0 * b + ax1 * l, o - ax0 * b + ax1 * l]);
        let (top, bottom) = (pc.y, pc.y - fd.h);
        let cap = cap_at(o);
        let (vol, a) = h.volume(&q, bottom, cap, true);
        // la columna que empieza en su nodo
        let mut col = 0.0;
        for c in ents {
            let Some(ElementData::Member(md)) = c.element() else { continue };
            if c.entity != "COLUMN" || c.pts.len() < 6 {
                continue;
            }
            let base = if c.pts[1] <= c.pts[4] { DVec3::new(c.pts[0], c.pts[1], c.pts[2]) } else { DVec3::new(c.pts[3], c.pts[4], c.pts[5]) };
            if (base.x - f.pts[0]).abs() > 0.01 || (base.z - f.pts[2]).abs() > 0.01 || (base.y - f.pts[1]).abs() > 0.01 {
                continue;
            }
            if let Some(sec) = ctx.sections.get(md.section.as_str()) {
                let outline = crate::elements::outline_of(sec);
                col += area2(&outline).abs() * (cap - base.y.max(bottom)).max(0.0);
            }
        }
        let pad = fd.b * fd.l * (top.min(cap) - bottom).max(0.0);
        let full = area2(&q);
        r.pit_list.push(Pit {
            footing: f.id.clone(),
            trench: false,
            corners: q,
            bottom,
            cap,
            volume: vol,
            pad,
            column: col,
            backfill: (vol - pad - col).max(0.0),
            covered: if full > 0.0 { a / full } else { 0.0 },
        });
    }
    // zanjas de zapatas corridas: la zapata agrandada por el margen, menos lo que ocupa su muro de corte
    for f in ents {
        let Some(ElementData::StripFooting(sd)) = f.element() else { continue };
        if f.pts.len() < 6 {
            continue;
        }
        let (p0, p1) = (DVec2::new(f.pts[0], f.pts[2]), DVec2::new(f.pts[3], f.pts[5]));
        let len = p0.distance(p1);
        if len <= 0.0 {
            continue;
        }
        let u = (p1 - p0) / len;
        let n = DVec2::new(u.y, -u.x) * (sd.b / 2.0);
        let q = ccw(grown(&[p0 + n, p1 + n, p1 - n, p0 - n], g));
        let top = f.pts[1];
        let bottom = top - sd.h;
        let cap = cap_at((p0 + p1) / 2.0);
        let (vol, a) = h.volume(&q, bottom, cap, true);
        let wall = ents.iter().find(|w| w.id == sd.wall).and_then(|w| match w.element() {
            Some(ElementData::ShearWall(wd)) if w.pts.len() >= 6 => {
                Some(DVec2::new(w.pts[0], w.pts[2]).distance(DVec2::new(w.pts[3], w.pts[5])) * wd.thickness * (cap - top.max(bottom)).max(0.0))
            }
            _ => None,
        });
        let col = wall.unwrap_or(0.0);
        let pad = if sd.h > 0.0 { sd.b * sd.h * len * (top.min(cap) - bottom).max(0.0) / sd.h } else { 0.0 };
        let full = area2(&q);
        r.pit_list.push(Pit {
            footing: f.id.clone(),
            trench: true,
            corners: q,
            bottom,
            cap,
            volume: vol,
            pad,
            column: col,
            backfill: (vol - pad - col).max(0.0),
            covered: if full > 0.0 { a / full } else { 0.0 },
        });
    }
    let short = r.pit_list.iter().filter(|p| p.covered < 0.999).count();
    for p in &r.pit_list {
        if p.trench {
            r.trenches += p.volume;
        } else {
            r.pits += p.volume;
        }
        r.backfill += p.backfill;
    }
    if short > 0 {
        r.warnings.push(format!("{short} footing pit(s) are partly outside the terrain: only what is over it counts"));
    }
    if r.work_area > 0.0 && r.work_area - covered > 0.01 * r.work_area {
        r.warnings.push(format!("{:.1} m2 of the site are outside the terrain's survey: they count as level with the platform", r.work_area - covered));
    }
    if r.work_area == 0.0 {
        r.warnings.push("No site to level: draw the building or give the plot".into());
    }
    r.surplus = r.cut + r.basement + r.pits + r.trenches - r.fill - r.backfill;
    r.haul = r.surplus.max(0.0) * td.swell;
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un plano inclinado: el volumen sobre un cuadrado es su altura media por su área.
    #[test]
    fn volumes_of_a_plane() {
        let pts: Vec<DVec3> = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (5.0, 5.0)]
            .iter()
            .map(|&(x, z)| DVec3::new(x, 1.0 + 0.1 * x, z))
            .collect();
        let h = Tin::new(&pts);
        assert!((h.area() - 100.0).abs() < 1e-9);
        let sq = vec![DVec2::new(2.0, 2.0), DVec2::new(6.0, 2.0), DVec2::new(6.0, 6.0), DVec2::new(2.0, 6.0)];
        // sobre 0: el suelo medio 1,4 x 16 m2
        let (v, a) = h.volume(&sq, 0.0, 1e30, true);
        assert!((v - 22.4).abs() < 1e-9 && (a - 16.0).abs() < 1e-9, "{v} {a}");
        // rellenando hasta 2: (2 - 1,4) x 16
        let (f, _) = h.volume(&sq, 2.0, 0.0, false);
        assert!((f - 9.6).abs() < 1e-9, "{f}");
        // excavado desde 0 con una tapa en 1,2: el suelo está sobre la tapa donde x > 2 -> todo con tapa salvo la franja x < 2
        let (c, _) = h.volume(&sq, 0.0, 1.2, true);
        assert!((c - 1.2 * 16.0).abs() < 1e-9, "{c}");
        assert!((h.elevation_at(5.0, 3.0).unwrap() - 1.5).abs() < 1e-9);
    }
}
