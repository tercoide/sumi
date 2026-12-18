//! Lo que limita a un muro (`Walls.Analyze`): su cabeza baja bajo cada viga o losa que cuelga sobre él, una columna en un
//! extremo lo corta en la cara de la columna, y donde dos muros se encuentran el que prevalece sigue (`JoinCut`,
//! `Prevails`). El resultado son sus piezas (desde, hasta a lo largo de la línea, altura), vueltas una `WallGrid` con los
//! huecos de las aberturas, desde la cual se construye la malla de cada capa (`cadWall.AddLayer`).

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use sumi_file::data::{MemberData, SlabData, WallData};
use sumi_file::{ElementData, Entity};

use crate::Ctx;

/// `Config.NodeTolerance`
pub const TOL: f64 = 0.001;

#[derive(Debug, Clone)]
enum Kind {
    /// Una viga o una losa, horizontal en `y`: su contorno en planta y cuánto cuelga bajo sus nodos.
    Flat { y: f64, footprint: Vec<DVec2>, depth: f64 },
    /// Una columna: su y más baja y más alta y su corte en planta, como triángulos.
    Column { lo: f64, hi: f64, tris: Vec<[DVec2; 3]> },
    Wall {
        a: DVec3,
        b: DVec3,
        type_name: String,
        exterior: bool,
    },
}

#[derive(Debug, Clone)]
struct Support {
    id: String,
    kind: Kind,
}

/// Las vigas, losas, columnas y muros de un Modelo, indexados por altura (`Walls.Candidates`, `IndexCandidates`).
#[derive(Debug, Default)]
pub struct Supports {
    list: Vec<Support>,
    /// mm de altura -> lugares en `list` (vigas y losas a una altura, muros por su base)
    at_height: HashMap<i64, Vec<usize>>,
    columns: Vec<usize>,
    /// Id de losa -> su tipo de piso
    slab_floors: HashMap<String, String>,
}

impl Supports {
    pub fn new(ctx: &Ctx, entities: &[Entity]) -> Self {
        let mut s = Supports::default();
        for e in entities {
            if !e.visible || !matches!(e.entity.as_str(), "BEAM" | "SLAB" | "COLUMN" | "WALL") {
                continue;
            }
            let pts: Vec<DVec3> = e.points().map(DVec3::from).collect();
            if pts.is_empty() {
                continue;
            }
            let kind = match e.element() {
                Some(ElementData::Member(d)) if e.entity == "COLUMN" => column(ctx, &pts, &d),
                Some(ElementData::Member(d)) => beam(ctx, &pts, &d),
                Some(ElementData::Slab(d)) => {
                    if !d.floor_type.is_empty() {
                        s.slab_floors.insert(e.id.clone(), d.floor_type.clone());
                    }
                    slab(&pts, &d)
                }
                Some(ElementData::Wall(d)) if pts.len() >= 2 => Some(Kind::Wall {
                    a: pts[0],
                    b: pts[1],
                    type_name: d.type_name.clone(),
                    exterior: d.exterior == "A" || d.exterior == "B",
                }),
                _ => None,
            };
            let Some(kind) = kind else { continue };
            let k = s.list.len();
            match &kind {
                Kind::Column { .. } => s.columns.push(k),
                Kind::Flat { y, .. } => s.at_height.entry(key(*y)).or_default().push(k),
                Kind::Wall { a, .. } => s.at_height.entry(key(a.y)).or_default().push(k),
            }
            s.list.push(Support {
                id: e.id.clone(),
                kind,
            });
        }
        s
    }

    /// Lo que está indexado en y (también los mm vecinos), en el orden del Modelo dentro de cada mm.
    fn at(&self, y: f64) -> Vec<usize> {
        let k0 = key(y);
        let n = (TOL * 1000.0).ceil().max(1.0) as i64;
        let mut v = Vec::new();
        for k in k0 - n..=k0 + n {
            if let Some(l) = self.at_height.get(&k) {
                v.extend_from_slice(l);
            }
        }
        v
    }

    pub fn slab_floor_type(&self, id: &str) -> Option<&str> {
        self.slab_floors.get(id).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

fn key(y: f64) -> i64 {
    (y * 1000.0).round() as i64
}

fn all_at(pts: &[DVec3], y: f64) -> bool {
    pts.iter().all(|p| (p.y - y).abs() <= TOL)
}

fn beam(ctx: &Ctx, pts: &[DVec3], d: &MemberData) -> Option<Kind> {
    if pts.len() < 2 || !all_at(pts, pts[0].y) {
        return None;
    }
    let sec = ctx.sections.get(d.section.as_str());
    let half = sec.map(|s| s.b / 2.0).unwrap_or(0.0);
    let h = sec.map(|s| s.h).unwrap_or(0.0);
    let (a, b) = (pts[0], pts[1]);
    let (ux, uz) = (b.x - a.x, b.z - a.z);
    let l = (ux * ux + uz * uz).sqrt();
    let footprint = if l <= 0.0 {
        vec![DVec2::new(a.x, a.z); 3]
    } else {
        let (ux, uz) = (ux / l * half, uz / l * half);
        vec![
            DVec2::new(a.x + uz, a.z - ux),
            DVec2::new(b.x + uz, b.z - ux),
            DVec2::new(b.x - uz, b.z + ux),
            DVec2::new(a.x - uz, a.z + ux),
        ]
    };
    Some(Kind::Flat {
        y: a.y,
        footprint,
        depth: if d.hang != 0 { h } else { h / 2.0 },
    })
}

fn slab(pts: &[DVec3], d: &SlabData) -> Option<Kind> {
    if pts.len() < 4 || !all_at(pts, pts[0].y) {
        return None;
    }
    Some(Kind::Flat {
        y: pts[0].y,
        footprint: pts[..4].iter().map(|p| DVec2::new(p.x, p.z)).collect(),
        depth: if d.hang != 0 {
            d.thickness
        } else {
            d.thickness / 2.0
        },
    })
}

/// El corte de la columna en planta: su sección en su tope, como lo es la cara superior de la malla (`PlanFill`).
fn column(ctx: &Ctx, pts: &[DVec3], d: &MemberData) -> Option<Kind> {
    if pts.len() < 2 {
        return None;
    }
    let (a, b) = (pts[0], pts[1]);
    let [_, y, z] = crate::elements::member_axes(a, b, d.rotation)?;
    let mut outline = crate::elements::section_outline(ctx, &d.section);
    if d.flip != 0 {
        outline.iter_mut().for_each(|p| p.x = -p.x);
        outline.reverse();
    }
    let top = if b.y >= a.y { b } else { a };
    let flat: Vec<DVec2> = outline
        .iter()
        .map(|p| {
            let w = top + z * p.x + y * p.y;
            DVec2::new(w.x, w.z)
        })
        .collect();
    let tris = crate::builder::ear_clip(&flat)
        .into_iter()
        .map(|[i, j, k]| [flat[i], flat[j], flat[k]])
        .collect();
    Some(Kind::Column {
        lo: a.y.min(b.y),
        hi: a.y.max(b.y),
        tris,
    })
}

/// La parte de la línea p0..p1 dentro de un contorno convexo: (t0, t1) de 0 a 1 (`Walls.Clip`).
fn clip(p0: DVec2, p1: DVec2, f: &[DVec2]) -> Option<(f64, f64)> {
    let n = f.len();
    if n < 3 {
        return None;
    }
    let d = p1 - p0;
    let area: f64 = (0..n).map(|i| f[i].perp_dot(f[(i + 1) % n])).sum();
    if area == 0.0 {
        return None;
    }
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..n {
        let e = f[(i + 1) % n] - f[i];
        // hacia adentro
        let nn = if area > 0.0 {
            DVec2::new(-e.y, e.x)
        } else {
            DVec2::new(e.y, -e.x)
        };
        let q = (p0 - f[i]).dot(nn);
        let r = d.dot(nn);
        if r.abs() <= 1e-12 {
            if q < -1e-9 {
                return None;
            }
            continue;
        }
        if r > 0.0 {
            t0 = t0.max(-q / r);
        } else {
            t1 = t1.min(-q / r);
        }
    }
    (t1 - t0 > 1e-9).then_some((t0, t1))
}

/// Cuánto de la línea, desde un extremo, cae dentro de esos triángulos (`Walls.CutFrom`).
fn cut_from(p0: DVec2, p1: DVec2, tris: &[[DVec2; 3]], len: f64, from_end: bool) -> f64 {
    let mut done = 0.0;
    let mut grew = true;
    while grew {
        grew = false;
        for t in tris {
            let Some((t0, t1)) = clip(p0, p1, t) else {
                continue;
            };
            let (a, b) = if from_end {
                ((1.0 - t1) * len, (1.0 - t0) * len)
            } else {
                (t0 * len, t1 * len)
            };
            if a <= done + 1e-6 && b > done + 1e-6 {
                done = b;
                grew = true;
            }
        }
    }
    done
}

/// La distancia en planta de (x, z) al eje de un muro; infinita pasados sus extremos (`Walls.DistanceToBeam`).
fn distance_to_axis(a: DVec3, b: DVec3, x: f64, z: f64) -> f64 {
    let (ux, uz) = (b.x - a.x, b.z - a.z);
    let l = (ux * ux + uz * uz).sqrt();
    if l <= 0.0 {
        return f64::INFINITY;
    }
    let (ux, uz) = (ux / l, uz / l);
    let q = (x - a.x) * ux + (z - a.z) * uz;
    if q < -TOL || q > l + TOL {
        return f64::INFINITY;
    }
    ((x - a.x) * uz - (z - a.z) * ux).abs()
}

/// El nivel sobre la base del muro (`Walls.HeadOf`); sin ninguno sobre él, su propia altura cuando la tiene (el hastial de un
/// piso superior), si no la del piso de abajo.
fn head_of(ctx: &Ctx, base: f64, height: f64) -> f64 {
    let Some(i) = ctx.levels.iter().position(|l| (l.elevation - base).abs() <= TOL) else {
        return base + if height > 0.0 { height } else { 3.0 };
    };
    if let Some(up) = ctx.levels.get(i + 1) {
        return up.elevation;
    }
    if height > 0.0 {
        return base + height;
    }
    if i > 0 {
        return base + ctx.levels[i].height;
    }
    base + 3.0
}

/// Espesores del núcleo, lado A y lado B de un tipo de muro.
pub fn type_thickness(ctx: &Ctx, name: &str) -> Option<(f64, f64, f64)> {
    let t = ctx.wall_types.iter().find(|t| t.name == name)?;
    let side = |finish: &str| -> f64 {
        ctx.finishes
            .get(finish)
            .map(|f| {
                f.layers
                    .iter()
                    .filter_map(|c| ctx.coats.get(c))
                    .map(|c| c.0.max(0.0))
                    .sum()
            })
            .unwrap_or(0.0)
    };
    Some((t.thickness, side(&t.finish_a), side(&t.finish_b)))
}

pub fn total(ctx: &Ctx, name: &str) -> f64 {
    type_thickness(ctx, name).map(|(c, a, b)| c + a + b).unwrap_or(0.0)
}

/// Si el muro a sigue y el b se corta (`Walls.Prevails`): el exterior, si no el más grueso, si no el primero dibujado.
pub fn prevails(ctx: &Ctx, a: (&str, &str, bool), b: (&str, &str, bool)) -> bool {
    let (ida, ta, ea) = a;
    let (idb, tb, eb) = b;
    if ea != eb {
        return ea;
    }
    let (ta, tb) = (total(ctx, ta), total(ctx, tb));
    if (ta - tb).abs() > 1e-6 {
        return ta > tb;
    }
    if ida.len() != idb.len() {
        return ida.len() < idb.len();
    }
    ida < idb
}

/// Cuáles son las piezas y límites de un muro.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Analysis {
    /// (desde, hasta a lo largo de la línea, altura)
    pub pieces: Vec<(f64, f64, f64)>,
    pub under: Vec<String>,
    pub over: Vec<String>,
    pub start: String,
    pub end: String,
}

/// `Walls.Analyze` para el muro `id` de `a` a `b`.
pub fn analyze(ctx: &Ctx, id: &str, a: DVec3, b: DVec3, d: &WallData) -> Analysis {
    let mut out = Analysis::default();
    let sup = &ctx.supports;
    let len = ((b.x - a.x).powi(2) + (b.z - a.z).powi(2)).sqrt();
    if len <= TOL {
        return out;
    }
    let (p0, p1) = (DVec2::new(a.x, a.z), DVec2::new(b.x, b.z));
    let base = a.y;
    let head = head_of(ctx, base, d.height);
    let (mut s_a, mut s_b) = (0.0f64, len);
    let mut breaks = vec![0.0, len];
    let mut spans: Vec<(f64, f64, f64)> = Vec::new();
    let near_base = sup.at(base);
    let mut near = near_base.clone();
    near.extend(sup.at(head));
    near.extend_from_slice(&sup.columns);
    for &k in &near {
        let s = &sup.list[k];
        match &s.kind {
            Kind::Flat {
                y,
                footprint,
                depth,
            } => {
                if (y - base).abs() <= TOL {
                    if clip(p0, p1, footprint).is_some() {
                        out.under.push(s.id.clone());
                    }
                } else if (y - head).abs() <= TOL {
                    let Some((t0, t1)) = clip(p0, p1, footprint) else {
                        continue;
                    };
                    out.over.push(s.id.clone());
                    spans.push((t0 * len, t1 * len, *depth));
                    breaks.push(t0 * len);
                    breaks.push(t1 * len);
                }
            }
            Kind::Column { lo, hi, tris } => {
                if *hi <= base + TOL || *lo >= head - TOL {
                    continue;
                }
                let c = cut_from(p0, p1, tris, len, false);
                if c > 0.0 && c > s_a {
                    s_a = c;
                    out.start = s.id.clone();
                }
                let c = cut_from(p0, p1, tris, len, true);
                if c > 0.0 && len - c < s_b {
                    s_b = len - c;
                    out.end = s.id.clone();
                }
            }
            Kind::Wall { .. } => {}
        }
    }
    // un muro en cada extremo libre
    for (k, end) in [a, b].into_iter().enumerate() {
        if (k == 0 && !out.start.is_empty()) || (k == 1 && !out.end.is_empty()) {
            continue;
        }
        for &j in &near_base {
            let s = &sup.list[j];
            let Kind::Wall {
                a: oa,
                b: ob,
                type_name,
                exterior,
            } = &s.kind
            else {
                continue;
            };
            if s.id == id || (oa.y - base).abs() > TOL {
                continue;
            }
            let half = ctx
                .wall_types
                .iter()
                .find(|t| &t.name == type_name)
                .map(|t| t.thickness / 2.0)
                .unwrap_or(0.0);
            if distance_to_axis(*oa, *ob, end.x, end.z) <= half + TOL {
                // JoinCut
                let (ax, az) = (b.x - a.x, b.z - a.z);
                let (bx, bz) = (ob.x - oa.x, ob.z - oa.z);
                let lb = (bx * bx + bz * bz).sqrt();
                let mut cut = 0.0;
                if lb > 0.0 {
                    let sin = (ax * bz - az * bx).abs() / (len * lb);
                    if sin >= 0.1 && ctx.wall_types.iter().any(|t| &t.name == type_name) {
                        let h = total(ctx, type_name) / 2.0 / sin;
                        let me = (id, d.type_name.as_str(), d.exterior == "A" || d.exterior == "B");
                        let other = (s.id.as_str(), type_name.as_str(), *exterior);
                        cut = if prevails(ctx, other, me) { h } else { -h };
                    }
                }
                if k == 0 {
                    out.start = s.id.clone();
                    s_a = cut;
                } else {
                    out.end = s.id.clone();
                    s_b = len - cut;
                }
                break;
            }
        }
    }
    breaks.push(s_a);
    breaks.push(s_b);
    breaks.sort_by(f64::total_cmp);
    for w in breaks.windows(2) {
        let lo = w[0].max(s_a);
        let hi = w[1].min(s_b);
        if hi - lo <= 1e-6 {
            continue;
        }
        let mid = ((lo + hi) / 2.0).clamp(0.0, len);
        let depth = spans
            .iter()
            .filter(|s| mid >= s.0 && mid <= s.1)
            .map(|s| s.2)
            .fold(0.0, f64::max);
        let mut h = head - base - depth;
        if d.height > 0.0 {
            h = h.min(d.height);
        }
        let h = h.max(0.01);
        match out.pieces.last_mut() {
            Some(last) if (last.2 - h).abs() <= 1e-9 && (last.1 - lo).abs() <= 1e-6 => last.1 = hi,
            _ => out.pieces.push((lo, hi, h)),
        }
    }
    out
}

/// Dónde empieza un muro sobre su base (`FloorLayers.WallLift`): un muro que no es de mampostería se apoya en el contrapiso
/// de las losas bajo él.
pub fn lift(ctx: &Ctx, d: &WallData, a: &Analysis) -> f64 {
    let Some(t) = ctx.wall_types.iter().find(|t| t.name == d.type_name) else {
        return 0.0;
    };
    if t.kind == "bricks" {
        return 0.0;
    }
    a.under
        .iter()
        .filter_map(|id| ctx.supports.slab_floor_type(id))
        .map(|f| crate::floors::subfloor_of(ctx, f))
        .fold(0.0, f64::max)
}

/// La cara de un muro como una grilla (`WallGrid`): cortes a lo largo (`s`) y hacia arriba (`y`), y qué celdas son muro.
#[derive(Debug, Clone, Default)]
pub struct Grid {
    pub s: Vec<f64>,
    pub y: Vec<f64>,
    solid: Vec<bool>,
}

impl Grid {
    /// piezas: desde, hasta, altura; huecos: desde, hasta, base, tope; from: donde empieza (sobre un contrapiso).
    pub fn build(pieces: &[(f64, f64, f64)], holes: &[(f64, f64, f64, f64)], from: f64) -> Self {
        let mut s = Vec::new();
        let mut y = vec![from];
        for p in pieces {
            s.push(p.0);
            s.push(p.1);
            if p.2 > from {
                y.push(p.2);
            }
        }
        for h in holes {
            s.push(h.0);
            s.push(h.1);
            for v in [h.2, h.3] {
                if v > from {
                    y.push(v);
                }
            }
        }
        let s = unique(s);
        let y = unique(y);
        let (ns, ny) = (s.len().saturating_sub(1), y.len().saturating_sub(1));
        let mut solid = vec![false; ns * ny];
        for j in 0..ny {
            let fy = (y[j] + y[j + 1]) / 2.0;
            for i in 0..ns {
                let fs = (s[i] + s[i + 1]) / 2.0;
                let mut on = pieces
                    .iter()
                    .any(|p| fs > p.0 && fs < p.1 && fy > from && fy < p.2);
                if holes
                    .iter()
                    .any(|h| fs > h.0 && fs < h.1 && fy > h.2 && fy < h.3)
                {
                    on = false;
                }
                solid[i + j * ns] = on;
            }
        }
        Grid { s, y, solid }
    }

    pub fn ns(&self) -> usize {
        self.s.len().saturating_sub(1)
    }

    pub fn ny(&self) -> usize {
        self.y.len().saturating_sub(1)
    }

    pub fn is_solid(&self, i: isize, j: isize) -> bool {
        if i < 0 || j < 0 || i as usize >= self.ns() || j as usize >= self.ny() {
            return false;
        }
        self.solid[i as usize + j as usize * self.ns()]
    }

    /// Los m2 llenos.
    pub fn area(&self) -> f64 {
        let mut f = 0.0;
        for j in 0..self.ny() {
            for i in 0..self.ns() {
                if self.is_solid(i as isize, j as isize) {
                    f += (self.s[i + 1] - self.s[i]) * (self.y[j + 1] - self.y[j]);
                }
            }
        }
        f
    }
}

fn unique(mut a: Vec<f64>) -> Vec<f64> {
    a.sort_by(f64::total_cmp);
    let mut r: Vec<f64> = Vec::with_capacity(a.len());
    for f in a {
        if r.last().is_none_or(|l| f - l > 1e-6) {
            r.push(f);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_and_cut() {
        let sq = [
            DVec2::new(0.0, -1.0),
            DVec2::new(1.0, -1.0),
            DVec2::new(1.0, 1.0),
            DVec2::new(0.0, 1.0),
        ];
        let (t0, t1) = clip(DVec2::new(-1.0, 0.0), DVec2::new(3.0, 0.0), &sq).unwrap();
        assert!((t0 - 0.25).abs() < 1e-12 && (t1 - 0.5).abs() < 1e-12);
        assert!(clip(DVec2::new(-1.0, 2.0), DVec2::new(3.0, 2.0), &sq).is_none());
        // una columna de 0,3 x 0,3 al inicio de una línea de 4 m: corte 0,15
        let c = [
            DVec2::new(-0.15, -0.15),
            DVec2::new(0.15, -0.15),
            DVec2::new(0.15, 0.15),
            DVec2::new(-0.15, 0.15),
        ];
        let tris = vec![[c[0], c[1], c[2]], [c[0], c[2], c[3]]];
        let cut = cut_from(DVec2::ZERO, DVec2::new(4.0, 0.0), &tris, 4.0, false);
        assert!((cut - 0.15).abs() < 1e-9, "{cut}");
        assert_eq!(cut_from(DVec2::ZERO, DVec2::new(4.0, 0.0), &tris, 4.0, true), 0.0);
    }

    #[test]
    fn grid_with_a_door() {
        let g = Grid::build(&[(0.0, 4.0, 2.6)], &[(1.0, 1.8, 0.0, 2.0)], 0.0);
        assert_eq!((g.ns(), g.ny()), (3, 2));
        assert!((g.area() - (4.0 * 2.6 - 0.8 * 2.0)).abs() < 1e-9);
    }
}
