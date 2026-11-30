//! The bill of quantities (`Quantities.module`), computed here rather than read from what Gambas saved: the
//! structure (shared volume counted once, in the user's order: columns, shear walls, beams, slabs, footings, strip
//! footings), stairs and lifts, walls with their coats and openings, floors and ceilings, plumbing, HVAC, electrical,
//! low currents, the wiring (from the circuits) and the earthworks. Rows keep Gambas' order and texts.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use serde_json::Value;
use sumi_file::data::ElementData;
use sumi_file::Entity;
use sumi_geom::floors::{area2, ccw, subtract};
use sumi_geom::{Ctx, Item};

use crate::doc::Doc;

const TOL: f64 = 0.001;

#[derive(Debug, Clone, Default)]
#[derive(serde::Serialize)]
pub struct Row {
    pub group: String,
    pub item: String,
    pub unit: String,
    pub qty: f64,
    pub area: f64,
    pub volume: f64,
    pub kg: f64,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Bill {
    pub rows: Vec<Row>,
    pub total_kg: f64,
    pub not_discounted: usize,
}

#[derive(Default)]
struct Acc {
    rows: Vec<Row>,
    at: HashMap<String, usize>,
}

impl Acc {
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, group: &str, item: &str, unit: &str, qty: f64, area: f64, volume: f64, kg: f64) {
        let key = format!("{group}|{item}");
        let k = *self.at.entry(key).or_insert_with(|| {
            self.rows.push(Row { group: group.into(), item: item.into(), unit: unit.into(), ..Default::default() });
            self.rows.len() - 1
        });
        let r = &mut self.rows[k];
        r.qty += qty;
        r.area += area;
        r.volume += volume;
        r.kg += kg;
    }
}

/// A number as Gambas' CStr writes it: no trailing zeros, no ".0".
pub fn gstr(f: f64) -> String {
    let s = format!("{:.10}", f);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A structural element as a vertical prism (`QtyPrism`): convex pieces in plan between two heights.
struct Prism {
    e: usize,
    polys: Vec<Vec<DVec2>>,
    y0: f64,
    y1: f64,
    factor: f64,
    free: bool,
    gross: f64,
    bx: (DVec2, DVec2),
}

impl Prism {
    fn new(e: usize, gross: f64) -> Prism {
        Prism { e, polys: vec![], y0: 0.0, y1: 0.0, factor: 1.0, free: false, gross, bx: (DVec2::ZERO, DVec2::ZERO) }
    }

    fn boxed(mut self) -> Prism {
        let pts = self.polys.iter().flatten();
        self.bx = pts.fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        self
    }
}

/// The rectangle in plan that holds a mesh, along a line from a to b (`BeamPrism`).
fn rect_along(it: &Item, a: DVec3, b: DVec3) -> Option<Vec<DVec2>> {
    let o = DVec2::new(a.x, a.z);
    let u = (DVec2::new(b.x, b.z) - o).normalize_or_zero();
    if u == DVec2::ZERO {
        return None;
    }
    let (mut s0, mut s1, mut n0, mut n1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for v in &it.geo.tris {
        let p = DVec2::new(v.pos[0] as f64, v.pos[2] as f64) - o;
        let (s, n) = (p.dot(u), u.perp_dot(p));
        (s0, s1, n0, n1) = (s0.min(s), s1.max(s), n0.min(n), n1.max(n));
    }
    if s0 > s1 {
        return None;
    }
    let w = DVec2::new(-u.y, u.x);
    Some(ccw(vec![o + u * s0 + w * n0, o + u * s1 + w * n0, o + u * s1 + w * n1, o + u * s0 + w * n1]))
}

fn pts(e: &Entity) -> Vec<DVec3> {
    e.points().map(DVec3::from).collect()
}

fn section_area(ctx: &Ctx, name: &str) -> Option<f64> {
    ctx.sections.get(name).map(|s| super::tabs::section_props(ctx, s).0)
}

/// In the user's order (`Quantities.Prisms`)
fn prisms(ctx: &Ctx, ents: &[Entity], items: &[Item], by_entity: &[Option<usize>]) -> Vec<Prism> {
    let item = |k: usize| by_entity.get(k).copied().flatten().map(|i| &items[i]);
    let mut out = Vec::new();
    for gender in ["COLUMN", "SHEARWALL", "BEAM", "SLAB", "FOOTING", "STRIPFOOTING"] {
        for (k, e) in ents.iter().enumerate() {
            if e.entity != gender {
                continue;
            }
            let p = pts(e);
            match (gender, e.element()) {
                ("COLUMN", Some(ElementData::Member(d))) if p.len() >= 2 => {
                    let len = p[0].distance(p[1]);
                    let mut q = Prism::new(k, section_area(ctx, &d.section).unwrap_or(0.0) * len);
                    let Some(it) = item(k) else { continue };
                    if (p[0].x - p[1].x).abs() > TOL || (p[0].z - p[1].z).abs() > TOL {
                        q.free = true;
                    } else {
                        (q.y0, q.y1) = (it.lo.y, it.hi.y);
                        // its plan: the triangles of its top cap
                        let top = it.hi.y as f32;
                        for t in it.geo.tris.chunks_exact(3) {
                            if t.iter().all(|v| (v.pos[1] - top).abs() < 1e-4) {
                                q.polys.push(ccw(t.iter().map(|v| DVec2::new(v.pos[0] as f64, v.pos[2] as f64)).collect()));
                            }
                        }
                        let a: f64 = q.polys.iter().map(|p| area2(p).abs()).sum();
                        if a > 0.0 && q.y1 > q.y0 {
                            q.factor = q.gross / (a * (q.y1 - q.y0));
                        }
                    }
                    out.push(q.boxed());
                }
                ("SHEARWALL", Some(ElementData::ShearWall(d))) if p.len() >= 2 => {
                    let Some(it) = item(k) else { continue };
                    // ShearWalls.Volume: its face less its openings, times its thickness
                    let (bottom, top) = (p[0].y, if p.len() >= 4 { p[2].y } else { p[0].y });
                    let len = DVec2::new(p[0].x, p[0].z).distance(DVec2::new(p[1].x, p[1].z));
                    let holes: f64 = d
                        .openings
                        .split('|')
                        .filter_map(|o| {
                            let v: Vec<f64> = o.split(';').filter_map(|x| x.trim().parse().ok()).collect();
                            (v.len() >= 4).then(|| v[2] * v[3])
                        })
                        .sum();
                    let mut q = Prism::new(k, (len * (top - bottom) - holes).max(0.0) * d.thickness);
                    match rect_along(it, p[0], p[1]) {
                        Some(r) => {
                            q.polys.push(r);
                            (q.y0, q.y1) = (it.lo.y, it.hi.y);
                            let len = DVec2::new(p[0].x, p[0].z).distance(DVec2::new(p[1].x, p[1].z));
                            let bx = len * d.thickness * (q.y1 - q.y0);
                            if bx > 0.0 {
                                q.factor = q.gross / bx;
                            }
                        }
                        None => q.free = true,
                    }
                    out.push(q.boxed());
                }
                ("BEAM", Some(ElementData::Member(d))) if p.len() >= 2 => {
                    let len = p[0].distance(p[1]);
                    let mut q = Prism::new(k, section_area(ctx, &d.section).unwrap_or(0.0) * len);
                    let Some(it) = item(k) else { continue };
                    if (p[0].y - p[1].y).abs() > TOL || len <= 0.0 {
                        q.free = true;
                    } else if let Some(r) = rect_along(it, p[0], p[1]) {
                        (q.y0, q.y1) = (it.lo.y, it.hi.y);
                        let o = DVec2::new(p[0].x, p[0].z);
                        let u = (DVec2::new(p[1].x, p[1].z) - o).normalize();
                        let (ls, ln) = ((r[1] - r[0]).length(), (r[3] - r[0]).length());
                        let _ = u;
                        if ls * ln * (q.y1 - q.y0) > 0.0 {
                            q.factor = q.gross / (ls * ln * (q.y1 - q.y0));
                        }
                        q.polys.push(r);
                    }
                    out.push(q.boxed());
                }
                ("SLAB", Some(ElementData::Slab(d))) if p.len() >= 4 => {
                    let t = d.thickness;
                    let c1 = (p[1] - p[0]).cross(p[2] - p[0]).length();
                    let c2 = (p[2] - p[0]).cross(p[3] - p[0]).length();
                    let mut q = Prism::new(k, (c1 + c2) / 2.0 * t);
                    if p.iter().any(|x| (x.y - p[0].y).abs() > TOL) {
                        q.free = true;
                    } else {
                        q.polys.push(ccw(p[..4].iter().map(|x| DVec2::new(x.x, x.z)).collect()));
                        (q.y0, q.y1) = if d.hang != 0 { (p[0].y - t, p[0].y) } else { (p[0].y - t / 2.0, p[0].y + t / 2.0) };
                    }
                    out.push(q.boxed());
                }
                ("FOOTING", Some(ElementData::Footing(d))) if !p.is_empty() => {
                    let (s, c) = d.rotation.to_radians().sin_cos();
                    let (ax0, ax1) = (DVec2::new(c, -s), DVec2::new(s, c));
                    let top = DVec3::new(p[0].x + d.dx, p[0].y - d.depth, p[0].z + d.dz);
                    let o = DVec2::new(top.x, top.z);
                    let (b, l) = (d.b / 2.0, d.l / 2.0);
                    let mut q = Prism::new(k, d.b * d.l * d.h);
                    q.polys.push(ccw(vec![o - ax0 * b - ax1 * l, o + ax0 * b - ax1 * l, o + ax0 * b + ax1 * l, o - ax0 * b + ax1 * l]));
                    (q.y0, q.y1) = (top.y - d.h, top.y);
                    out.push(q.boxed());
                }
                ("STRIPFOOTING", Some(ElementData::StripFooting(d))) if p.len() >= 2 => {
                    let (a, b) = (DVec2::new(p[0].x, p[0].z), DVec2::new(p[1].x, p[1].z));
                    let len = a.distance(b);
                    let mut q = Prism::new(k, d.b * d.h * len);
                    if len > 0.0 {
                        let u = (b - a) / len;
                        let n = DVec2::new(u.y, -u.x) * (d.b / 2.0);
                        q.polys.push(ccw(vec![a + n, b + n, b - n, a - n]));
                        (q.y0, q.y1) = (p[0].y - d.h, p[0].y);
                    } else {
                        q.free = true;
                    }
                    out.push(q.boxed());
                }
                _ => {}
            }
        }
    }
    out
}

/// What is left of a[i] without what the ones before it take (`NetVolume`).
fn net_volume(a: &[Prism], i: usize, grid: &HashMap<(i64, i64), Vec<usize>>) -> f64 {
    let q = &a[i];
    if q.free {
        return q.gross;
    }
    let cell = |x: f64| (x / 4.0).floor() as i64;
    let mut near: Vec<usize> = Vec::new();
    for ix in cell(q.bx.0.x)..=cell(q.bx.1.x) {
        for iz in cell(q.bx.0.y)..=cell(q.bx.1.y) {
            for &k in grid.get(&(ix, iz)).into_iter().flatten() {
                if k >= i {
                    break;
                }
                let h = &a[k];
                if h.y1 <= q.y0 || h.y0 >= q.y1 {
                    continue;
                }
                if h.bx.0.x >= q.bx.1.x || h.bx.1.x <= q.bx.0.x || h.bx.0.y >= q.bx.1.y || h.bx.1.y <= q.bx.0.y {
                    continue;
                }
                near.push(k);
            }
        }
    }
    near.sort_unstable();
    near.dedup();
    let mut breaks = vec![q.y0, q.y1];
    for &k in &near {
        if a[k].y0 > q.y0 {
            breaks.push(a[k].y0);
        }
        if a[k].y1 < q.y1 {
            breaks.push(a[k].y1);
        }
    }
    breaks.sort_by(f64::total_cmp);
    let mut vol = 0.0;
    for w in breaks.windows(2) {
        if w[1] - w[0] <= 1e-9 {
            continue;
        }
        let mid = (w[0] + w[1]) / 2.0;
        let mut region = q.polys.clone();
        for &k in &near {
            let h = &a[k];
            if h.y0 >= mid || h.y1 <= mid {
                continue;
            }
            for r in &h.polys {
                region = region.iter().flat_map(|p| subtract(p, r)).collect();
            }
        }
        let area: f64 = region.iter().map(|p| area2(p).abs()).sum();
        vol += area * (w[1] - w[0]) * q.factor;
    }
    vol
}

fn class_name(g: &str) -> &'static str {
    match g {
        "COLUMN" => "columns",
        "BEAM" => "beams",
        "SLAB" => "slabs",
        "FOOTING" => "footings",
        "SHEARWALL" => "shear walls",
        "STRIPFOOTING" => "strip footings",
        _ => "",
    }
}

/// The material an element is made of (`Materials.NameOf`).
fn material_of(ctx: &Ctx, e: &Entity) -> String {
    match e.element() {
        Some(ElementData::Member(d)) => ctx.sections.get(d.section.as_str()).map(|s| s.material.clone()).unwrap_or_default(),
        Some(ElementData::Slab(d)) => d.material,
        Some(ElementData::Footing(d)) => d.material,
        Some(ElementData::ShearWall(d)) => d.material,
        Some(ElementData::StripFooting(d)) => d.material,
        Some(ElementData::Stair(d)) => d.material,
        _ => String::new(),
    }
}

/// A table row by name (the file's own JSON).
fn named<'a>(list: &'a [Value], name: &str) -> Option<&'a Value> {
    list.iter().find(|v| v["Name"].as_str() == Some(name))
}

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// `Coats.MassOf`: its own mass, else material x thickness, else typical of its kind (kg/m2)
pub(crate) fn coat_mass(p: &sumi_file::Project, c: &Value) -> f64 {
    if f(c, "Mass") > 0.0 {
        return f(c, "Mass");
    }
    let t = f(c, "Thickness");
    if let Some(m) = c["Material"].as_str().and_then(|m| p.materials.iter().find(|x| x.name == m)) {
        if t > 0.0 && m.density > 0.0 {
            return m.density * t;
        }
    }
    match c["Kind"].as_str().unwrap_or("") {
        "render" => 30.0,
        "screed" => 60.0,
        "tiles" => 18.0,
        "membrane" => 4.0,
        "insulation" => 2.0,
        "paint" => 0.3,
        "primer" => 0.2,
        "varnish" => 0.15,
        "paper" => 0.4,
        "cladding" => 15.0,
        _ => 0.0,
    }
}

/// `Quantities.AddCoats`: each layer's area (the first `sub` ones `sub_area` when given)
fn add_coats(acc: &mut Acc, p: &sumi_file::Project, group: &str, names: &[String], area: f64, sub_area: Option<(f64, usize)>) {
    for (i, n) in names.iter().enumerate() {
        let Some(c) = named(&p.coats, n) else { continue };
        let a = match sub_area {
            Some((s, k)) if i < k => s,
            _ => area,
        };
        acc.add(group, n, "m2", a, a, a * f(c, "Thickness"), a * coat_mass(p, c));
    }
}

/// The highest level at or below y (`LevelName`)
fn level_name(ctx: &Ctx, y: f64) -> String {
    ctx.levels.iter().filter(|l| l.elevation <= y + TOL).max_by(|a, b| a.elevation.total_cmp(&b.elevation)).map(|l| l.name.clone()).unwrap_or_default()
}

fn low_y(e: &Entity) -> f64 {
    e.points().map(|p| p[1]).fold(f64::MAX, f64::min)
}

fn mm(d: f64) -> String {
    format!("{} mm", gstr(d))
}

/// `Quantities.Build`: the whole building, or one level (its name).
pub fn build(d: &Doc, level: &str) -> Bill {
    let Some(m) = d.project.models.get(d.model) else { return Bill::default() };
    let ents = &m.entities;
    let ctx = Ctx::with_entities(&d.project, ents);
    let p = &d.project;
    let in_level = |y: f64| level.is_empty() || level_name(&ctx, y) == level;
    let mut acc = Acc::default();
    let mut bill = Bill::default();

    // the structure
    let a = prisms(&ctx, ents, &d.items, &d.by_entity);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = |x: f64| (x / 4.0).floor() as i64;
    for (i, q) in a.iter().enumerate() {
        if q.free || q.polys.is_empty() {
            continue;
        }
        for ix in cell(q.bx.0.x)..=cell(q.bx.1.x) {
            for iz in cell(q.bx.0.y)..=cell(q.bx.1.y) {
                grid.entry((ix, iz)).or_default().push(i);
            }
        }
    }
    for i in 0..a.len() {
        let e = &ents[a[i].e];
        let pe = pts(e);
        let y = if e.entity == "COLUMN" && pe.len() >= 2 { pe[0].y.min(pe[1].y) } else { pe[0].y };
        if !in_level(y) {
            continue;
        }
        let vol = net_volume(&a, i, &grid);
        if a[i].free {
            bill.not_discounted += 1;
        }
        let name = material_of(&ctx, e);
        let mat = p.materials.iter().find(|x| x.name == name);
        let shown = if name.is_empty() { "no material".to_string() } else { name.clone() };
        let solid = match e.element() {
            Some(ElementData::Slab(s)) => vol * s.lightened,
            _ => vol,
        };
        let kg = mat.map(|m| solid * m.density).unwrap_or(0.0);
        let item = format!("{shown}, {}", class_name(&e.entity));
        if mat.is_some_and(|m| m.category == "metal") {
            acc.add("Structure", &item, "kg", kg, 0.0, solid, kg);
        } else {
            acc.add("Structure", &item, "m3", solid, 0.0, solid, kg);
        }
        if vol - solid > 1e-9 {
            acc.add("Structure", "Isopor blocks in slabs", "m3", vol - solid, 0.0, vol - solid, 0.0);
        }
    }

    // stairs and lifts
    for (k, e) in ents.iter().enumerate() {
        let Some(ElementData::Stair(sd)) = e.element() else { continue };
        let Some(it) = d.by_entity.get(k).copied().flatten().map(|i| &d.items[i]) else { continue };
        if sd.height <= 0.0 || e.pts.len() < 3 || !in_level(e.pts[1]) {
            continue;
        }
        let _ = it;
        let vol = sumi_geom::stairs::volume(DVec3::new(e.pts[0], e.pts[1], e.pts[2]), &sd);
        let name = if sd.material.is_empty() { "no material".to_string() } else { sd.material.clone() };
        let kg = p.materials.iter().find(|x| x.name == sd.material).map(|m| vol * m.density).unwrap_or(0.0);
        acc.add("Structure", &format!("{name}, stairs"), "m3", vol, 0.0, vol, kg);
        acc.add("Structure", "Stair steps", "u", sumi_geom::holes::stair_count(&sd) as f64, 0.0, 0.0, 0.0);
    }
    for e in ents {
        let Some(ElementData::Lift(ld)) = e.element() else { continue };
        if e.id.contains('~') || e.pts.len() < 3 || !in_level(e.pts[1]) {
            continue;
        }
        let machine = if ld.machine == "room" { "machine room" } else { "machine-room-less" };
        acc.add("Lifts", &format!("Lift, {} persons, {} stops, {machine}", ld.persons, ld.stops), "u", 1.0, 0.0, 0.0, 0.0);
    }

    // walls: net areas per core and coat, less the strips where a thicker one runs through
    let walls: Vec<(usize, sumi_file::data::WallData, Vec<DVec3>)> = ents
        .iter()
        .enumerate()
        .filter_map(|(k, e)| match e.element() {
            Some(ElementData::Wall(w)) if e.pts.len() >= 6 && p.wall_types.iter().any(|t| t.name == w.type_name) => Some((k, w, pts(e))),
            _ => None,
        })
        .collect();
    struct WallStat {
        net: f64,
        height: f64,
    }
    let stats: Vec<WallStat> = walls
        .iter()
        .map(|(k, w, pe)| {
            let an = sumi_geom::walls::analyze(&ctx, &ents[*k].id, pe[0], pe[1], w);
            let lift = sumi_geom::walls::lift(&ctx, w, &an);
            let holes: Vec<(f64, f64, f64, f64)> = opening_list(p, &w.openings).into_iter().map(|o| (o.from, o.from + o.w, o.sill, o.sill + o.h)).collect();
            let net = sumi_geom::walls::Grid::build(&an.pieces, &holes, lift).area();
            let height = an.pieces.iter().map(|x| x.2).fold(0.0, f64::max);
            WallStat { net, height }
        })
        .collect();
    let rects: Vec<Option<Vec<DVec2>>> =
        walls.iter().map(|(k, w, pe)| sumi_geom::floors::wall_rect(&ctx, &ents[*k].id, pe, w).map(|r| ccw(r.2))).collect();
    let mut lost: HashMap<usize, f64> = HashMap::new();
    let mut order: Vec<usize> = (0..walls.len()).collect();
    order.sort_by(|&i, &j| walls[i].2[0].y.total_cmp(&walls[j].2[0].y).then(i.cmp(&j)));
    let bx = |r: &[DVec2]| r.iter().fold((DVec2::MAX, DVec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    for u in 0..order.len() {
        for v in u + 1..order.len() {
            if walls[order[v]].2[0].y - walls[order[u]].2[0].y > TOL {
                break;
            }
            let (i, j) = (order[u].min(order[v]), order[u].max(order[v]));
            let (Some(ri), Some(rj)) = (&rects[i], &rects[j]) else { continue };
            let (bi, bj) = (bx(ri), bx(rj));
            if bi.1.x < bj.0.x || bj.1.x < bi.0.x || bi.1.y < bj.0.y || bj.1.y < bi.0.y {
                continue;
            }
            // the overlap of the two rectangles
            let mut o = ri.clone();
            let n = rj.len();
            for k in 0..n {
                o = clip_left(&o, rj[k], rj[(k + 1) % n]);
                if o.len() < 3 {
                    break;
                }
            }
            if o.len() < 3 {
                continue;
            }
            let area = area2(&o).abs();
            if area <= 1e-9 {
                continue;
            }
            let (wi, wj) = (&walls[i].1, &walls[j].1);
            let (ei, ej) = (&ents[walls[i].0], &ents[walls[j].0]);
            let ext = |w: &sumi_file::data::WallData| w.exterior == "A" || w.exterior == "B";
            let a_wins = sumi_geom::walls::prevails(&ctx, (&ei.id, &wi.type_name, ext(wi)), (&ej.id, &wj.type_name, ext(wj)));
            let loser = if a_wins { j } else { i };
            let width = sumi_geom::walls::total(&ctx, &walls[loser].1.type_name);
            let h = stats[i].height.min(stats[j].height);
            if width > 0.0 {
                *lost.entry(loser).or_default() += area / width * h;
            }
        }
    }
    for (n, (k, w, pe)) in walls.iter().enumerate() {
        if !in_level(pe[0].y) {
            continue;
        }
        let Some(t) = p.wall_types.iter().find(|t| t.name == w.type_name) else { continue };
        let net = (stats[n].net - lost.get(&n).copied().unwrap_or(0.0)).max(0.0);
        let core = t.extra.get("Core").and_then(Value::as_str).unwrap_or("");
        let core_kg = match named(&p.core_types, core) {
            Some(c) if !core.is_empty() => f(c, "Mass"),
            _ => p.materials.iter().find(|m| m.name == t.material).map(|m| m.density * t.thickness).unwrap_or(0.0),
        };
        let item = if core.is_empty() { format!("{} {}", t.material, gstr(t.thickness)) } else { core.to_string() };
        acc.add("Walls", &item, "m2", net, net, net * t.thickness, core_kg * net);
        add_coats(&mut acc, p, "Walls", &sumi_geom::floors::layers_of(&ctx, &t.finish_a), net, None);
        add_coats(&mut acc, p, "Walls", &sumi_geom::floors::layers_of(&ctx, &t.finish_b), net, None);
        let _ = k;
    }
    for (_, w, pe) in &walls {
        if !in_level(pe[0].y) {
            continue;
        }
        for o in opening_list(p, &w.openings) {
            acc.add("Openings", &o.name, "u", 1.0, o.w * o.h, 0.0, o.w * o.h * o.mass);
        }
    }

    // floors and ceilings
    for e in ents {
        let Some(ElementData::Slab(sd)) = e.element() else { continue };
        let pe = pts(e);
        if pe.len() < 4 || !in_level(pe[0].y) {
            continue;
        }
        let Some((top, bottom)) = ctx.floor_types.get(&sd.floor_type) else { continue };
        let (at, ab) = (sumi_geom::floors::layers_of(&ctx, top), sumi_geom::floors::layers_of(&ctx, bottom));
        let (area, sub, finish) = sumi_geom::floors::stats(&ctx, &pe);
        let nsub = sumi_geom::floors::subfloor_count(&ctx, &at);
        add_coats(&mut acc, p, "Floors", &at, finish, Some((sub, nsub)));
        add_coats(&mut acc, p, "Ceilings", &ab, area, None);
    }

    // plumbing and HVAC
    for e in ents {
        if e.pts.is_empty() {
            continue;
        }
        match e.element() {
            Some(ElementData::PlumbFix(x)) => {
                if !in_level(e.pts[1]) {
                    continue;
                }
                let title = super::tabs::kind_title(&x.kind, "");
                if super::tabs::is_hvac_kind(&x.kind) {
                    acc.add("HVAC", title, "u", 1.0, 0.0, 0.0, 0.0);
                } else {
                    acc.add("Plumbing", title, "u", 1.0, 0.0, 0.0, 0.0);
                }
            }
            Some(ElementData::Pipe(x)) if e.pts.len() >= 6 => {
                if !in_level(low_y(e)) {
                    continue;
                }
                let sys = match x.system.as_str() {
                    "cold" => "Cold water",
                    "hot" => "Hot water",
                    "drain" => "Drain",
                    s => s,
                };
                let item = format!("{sys} pipe {}", mm(x.diameter));
                acc.add("Plumbing", &item, "m", x.length, 0.0, 0.0, 0.0);
                if x.elbows != 0 {
                    acc.add("Plumbing", &format!("{item}: elbows"), "u", x.elbows as f64, 0.0, 0.0, 0.0);
                }
            }
            Some(ElementData::Duct(x)) if e.pts.len() >= 6 => {
                if !level.is_empty() {
                    continue;
                }
                let (group, item) = match x.usage.as_str() {
                    "cables" => ("Electrical", "Cable shaft"),
                    "air" => ("HVAC", "Air shaft"),
                    _ => ("Plumbing", "Plumbing shaft"),
                };
                let n = e.pts.len();
                acc.add(group, &format!("{item} {} x {}", gstr(x.width), gstr(x.depth)), "m", (e.pts[n - 2] - e.pts[1]).abs(), 0.0, 0.0, 0.0);
            }
            Some(ElementData::AirDuct(x)) if e.pts.len() >= 6 => {
                if !in_level(low_y(e)) {
                    continue;
                }
                let item = if x.shape == "round" { format!("Air duct round {}", gstr(x.width)) } else { format!("Air duct {} x {}", gstr(x.width), gstr(x.height)) };
                acc.add("HVAC", &item, "m", x.length, x.area, 0.0, 0.0);
                if x.elbows != 0 {
                    acc.add("HVAC", &format!("{item}: elbows"), "u", x.elbows as f64, 0.0, 0.0, 0.0);
                }
            }
            _ => {}
        }
    }

    // electrical and low currents: boxes, then conduits
    for e in ents {
        let Some(ElementData::ElecBox(x)) = e.element() else { continue };
        if e.pts.len() < 3 || !in_level(e.pts[1]) {
            continue;
        }
        let sys = if x.system.is_empty() { "power" } else { x.system.as_str() };
        if sys == "power" {
            let mut item = super::tabs::kind_title(&x.kind, sys).to_string();
            if !x.device.is_empty() && x.device != "general" && x.device != x.kind {
                item += &format!(": {}", device_title(&x.device).to_lowercase());
            }
            acc.add("Electrical", &item, "u", 1.0, 0.0, 0.0, 0.0);
        } else {
            acc.add("Low currents", &format!("{}: {}", system_title(sys), super::tabs::kind_title(&x.kind, sys)), "u", 1.0, 0.0, 0.0, 0.0);
        }
    }
    for e in ents {
        let Some(ElementData::Conduit(x)) = e.element() else { continue };
        if e.pts.len() < 6 || !in_level(low_y(e)) {
            continue;
        }
        let sys = if x.system.is_empty() { "power" } else { x.system.as_str() };
        let (group, item) = match sys {
            "refrigerant" | "condensate" | "heating" => {
                let t = match sys {
                    "refrigerant" => "Refrigerant",
                    "condensate" => "Condensate",
                    _ => "Heating water",
                };
                ("HVAC", format!("{t} line {} {}", x.tube, mm(x.diameter)))
            }
            "power" => ("Electrical", format!("Conduit {} {}", x.tube, mm(x.diameter))),
            _ => ("Low currents", format!("Conduit {} {}", x.tube, mm(x.diameter))),
        };
        acc.add(group, &item, "m", x.length, 0.0, 0.0, 0.0);
        for (what, n) in [("connectors", x.connectors), ("couplings", x.couplings), ("curves", x.curves)] {
            if n != 0 {
                acc.add(group, &format!("{item}: {what}"), "u", n as f64, 0.0, 0.0, 0.0);
            }
        }
    }
    // the wiring (computed again, as Gambas' Wiring.Info): each circuit's cable (its conductors and the PE) and
    // breaker, on its board's level; then the feeders, on the level of what they feed
    if !p.circuits.is_empty() {
        let by_id: HashMap<&str, &Entity> = ents.iter().map(|e| (e.id.as_str(), e)).collect();
        let on_level = |id: &str| by_id.get(id).is_some_and(|b| b.pts.len() >= 3 && in_level(b.pts[1]));
        let sized = super::wiring::size(p, ents);
        let row = |acc: &mut Acc, section: f64, cable: f64, breaker: f64, phases: i64| {
            let n = if phases == 3 { 4.0 } else { 2.0 };
            acc.add("Wiring", &format!("Cable {} mm2", gstr(section)), "m", cable * (n + 1.0), 0.0, 0.0, 0.0);
            acc.add("Wiring", &format!("Breaker {} A {}", gstr(breaker), if phases == 3 { "3P+N" } else { "1P+N" }), "u", 1.0, 0.0, 0.0, 0.0);
        };
        for c in &sized.circuits {
            if !level.is_empty() && !on_level(&c.board) {
                continue;
            }
            row(&mut acc, c.section, c.cable, c.breaker, c.phases);
        }
        for fd in &sized.feeders {
            if !level.is_empty() && !on_level(&fd.to) {
                continue;
            }
            row(&mut acc, fd.section, fd.length, fd.breaker, fd.phases);
        }
    }

    // earthworks: the whole building or the lowest level
    if level.is_empty() || ctx.levels.first().is_some_and(|l| l.name == level) {
        if let Some(r) = d.earthworks() {
            let g = "Earthworks";
            for (item, unit, v, is_area) in [
                ("Clearing of the site", "m2", r.work_area, true),
                ("Levelling and setting out", "m2", r.footprint, true),
                ("Cut to the platform", "m3", r.cut, false),
                ("Fill to the platform", "m3", r.fill, false),
                ("Basement excavation", "m3", r.basement, false),
                ("Footing pits", "m3", r.pits, false),
                ("Wall footing trenches", "m3", r.trenches, false),
                ("Backfill around footings", "m3", r.backfill, false),
            ] {
                if v > 1e-6 {
                    acc.add(g, item, unit, v, if is_area { v } else { 0.0 }, if is_area { 0.0 } else { v }, 0.0);
                }
            }
            if r.surplus > 1e-6 {
                acc.add(g, "Surplus earth to carry away", "m3", r.surplus, 0.0, r.surplus, 0.0);
                acc.add(g, &format!("Loading and haulage of the surplus (loose, swell {})", gstr(r.swell)), "m3", r.haul, 0.0, r.haul, 0.0);
            } else if r.surplus < -1e-6 {
                acc.add(g, "Earth to bring in", "m3", -r.surplus, 0.0, -r.surplus, 0.0);
            }
        }
    }
    bill.total_kg = acc.rows.iter().map(|r| r.kg).sum();
    bill.rows = acc.rows;
    bill
}

/// What of p is left of a->b.
fn clip_left(p: &[DVec2], a: DVec2, b: DVec2) -> Vec<DVec2> {
    let n = p.len();
    let mut r = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (si, sj) = ((b - a).perp_dot(p[i] - a), (b - a).perp_dot(p[j] - a));
        if si >= 0.0 {
            r.push(p[i]);
        }
        if (si > 0.0 && sj < 0.0) || (si < 0.0 && sj > 0.0) {
            r.push(p[i] + (p[j] - p[i]) * (si / (si - sj)));
        }
    }
    r
}

struct Opening {
    name: String,
    from: f64,
    w: f64,
    h: f64,
    sill: f64,
    mass: f64,
}

/// A wall's openings (`Walls.OpeningsOf`): "type;from;sill|..."
fn opening_list(p: &sumi_file::Project, s: &str) -> Vec<Opening> {
    if s.is_empty() || s == "none" {
        return vec![];
    }
    s.split('|')
        .filter_map(|o| {
            let x: Vec<&str> = o.split(';').collect();
            let t = named(&p.opening_types, x.first()?)?;
            let from = x.get(1)?.trim().parse().ok()?;
            let sill = x.get(2).and_then(|v| v.trim().parse().ok()).unwrap_or(f(t, "Sill"));
            Some(Opening { name: x[0].to_string(), from, w: f(t, "Width"), h: f(t, "Height"), sill, mass: f(t, "Mass") })
        })
        .collect()
}

/// `Loads.DeviceTitle`
fn device_title(device: &str) -> &str {
    match device {
        "general" => "General-use outlet",
        "counter" => "Counter outlet",
        "basin" => "Bathroom outlet",
        "fridge" => "Refrigerator",
        "microwave" => "Microwave oven",
        "hood" => "Extractor hood",
        "tv" => "TV",
        "computer" => "Computer",
        "printer" => "Printer",
        "oven" => "Electric oven",
        "cooktop" => "Electric cooktop",
        "dishwasher" => "Dishwasher",
        "washer" => "Washing machine",
        "dryer" => "Tumble dryer",
        "waterheater" => "Electric water heater",
        "pump" => "Pump",
        "gate" => "Gate motor",
        "lift" => "Lift",
        d => d,
    }
}

/// `LowCurrent.SystemTitle`
fn system_title(s: &str) -> &str {
    match s {
        "alarm" => "Alarm",
        "fire" => "Fire detection",
        "cctv" => "CCTV",
        "data" => "Data / internet",
        "intercom" => "Intercom",
        "tv" => "TV",
        "audio" => "Audio",
        "access" => "Access control",
        "automation" => "Home automation",
        "low" => "Shared",
        s => s,
    }
}

/// The Quantities tab's state: the bill kept for one revision of the design and one level.
#[derive(Default)]
pub struct QtyUi {
    pub level: String,
    cache: Option<(u64, String, Bill)>,
}

impl super::App {
    pub(super) fn quantities_tab(&mut self, ui: &mut egui::Ui) {
        use egui_extras::{Column, TableBuilder};
        use sumi_i18n::{t, tf};
        let Some(d) = &self.doc else { return };
        let levels: Vec<String> = d.levels.iter().map(|l| l.name.clone()).collect();
        let q = &mut self.qty_ui;
        ui.horizontal(|ui| {
            ui.label(t("Level"));
            let shown = if q.level.is_empty() { t("Whole building").to_string() } else { q.level.clone() };
            egui::ComboBox::from_id_salt("qty level").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut q.level, String::new(), t("Whole building"));
                for l in &levels {
                    ui.selectable_value(&mut q.level, l.clone(), l);
                }
            });
        });
        if q.cache.as_ref().is_none_or(|c| c.0 != d.revision || c.1 != q.level) {
            q.cache = Some((d.revision, q.level.clone(), build(d, &q.level)));
        }
        let Some((_, _, b)) = &q.cache else { return };
        ui.label(tf(
            "The bill of materials: shared volume counted once (columns, shear walls, beams, slabs, footings), walls and floors as net areas per core and coat, the installations, the wiring and the earthworks. {0} kg in all.",
            &[&format!("{:.0}", b.total_kg)],
        ));
        if b.not_discounted > 0 {
            ui.colored_label(egui::Color32::from_rgb(230, 170, 60), tf("{0} inclined elements count whole: nothing is discounted from them", &[&b.not_discounted.to_string()]));
        }
        let room = (ui.available_height() - 10.0).max(80.0);
        TableBuilder::new(ui)
            .id_salt("qty")
            .max_scroll_height(room)
            .striped(true)
            .resizable(true)
            .auto_shrink([false, false])
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(110.0))
            .column(Column::initial(420.0).clip(true))
            .column(Column::initial(50.0))
            .columns(Column::initial(95.0), 3)
            .column(Column::remainder())
            .header(22.0, |mut h| {
                for c in ["Group", "Item", "Unit", "Quantity", "Area m2", "Volume m3", "kg"] {
                    h.col(|ui| {
                        ui.strong(t(c));
                    });
                }
            })
            .body(|body| {
                body.rows(20.0, b.rows.len(), |mut row| {
                    let r = &b.rows[row.index()];
                    let opt = |v: f64, k: usize| if v.abs() > 1e-9 { format!("{v:.k$}") } else { String::new() };
                    for c in [t(&r.group).to_string(), r.item.clone(), r.unit.clone(), format!("{:.2}", r.qty), opt(r.area, 2), opt(r.volume, 3), opt(r.kg, 0)] {
                        row.col(|ui| {
                            ui.label(c);
                        });
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base project's bill against what Gambas saved, row by row.
    #[test]
    fn bill_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let saved: Vec<(String, f64, f64, f64, f64)> = p.quantities.as_ref().unwrap()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["key"].as_str().unwrap().to_string(), r["qty"].as_f64().unwrap(), r["area"].as_f64().unwrap(), r["volume"].as_f64().unwrap(), r["kg"].as_f64().unwrap()))
            .collect();
        let d = Doc::from_project(p);
        let b = build(&d, "");
        let got: HashMap<String, &Row> = b.rows.iter().map(|r| (format!("{}|{}", r.group, r.item), r)).collect();
        let mut bad = Vec::new();
        for (k, q, a, v, kg) in &saved {
            match got.get(k) {
                None => bad.push(format!("missing {k}")),
                Some(r) => {
                    let close = |x: f64, y: f64| (x - y).abs() <= 1e-3 * y.abs().max(1.0);
                    if !(close(r.qty, *q) && close(r.area, *a) && close(r.volume, *v) && close(r.kg, *kg)) {
                        bad.push(format!("{k}: rust {:.4} {:.4} {:.4} {:.3} gambas {q:.4} {a:.4} {v:.4} {kg:.3}", r.qty, r.area, r.volume, r.kg));
                    }
                }
            }
        }
        for r in &b.rows {
            let k = format!("{}|{}", r.group, r.item);
            if !saved.iter().any(|s| s.0 == k) {
                bad.push(format!("extra {k} {:.4}", r.qty));
            }
        }
        println!("{} rows computed, {} saved, total {:.1} kg", b.rows.len(), saved.len(), b.total_kg);
        assert_eq!(b.rows.len(), saved.len());
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }
}

#[cfg(test)]
mod hotel {
    use super::*;

    #[test]
    #[ignore]
    fn hotel_bill() {
        let f = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
        let (p, _) = sumi_file::load(&f).unwrap();
        let saved: Vec<(String, f64)> = p.quantities.as_ref().map(|q| q["rows"].as_array().unwrap().iter().map(|r| (r["key"].as_str().unwrap().to_string(), r["qty"].as_f64().unwrap())).collect()).unwrap_or_default();
        let d = Doc::from_project(p);
        let t = std::time::Instant::now();
        let b = build(&d, "");
        println!("{} rows in {:.2} s, {} saved", b.rows.len(), t.elapsed().as_secs_f64(), saved.len());
        let got: HashMap<String, f64> = b.rows.iter().map(|r| (format!("{}|{}", r.group, r.item), r.qty)).collect();
        let mut n = 0;
        for (k, q) in &saved {
            let g = got.get(k).copied();
            if g.is_none_or(|g| (g - q).abs() > 1e-3 * q.abs().max(1.0)) {
                println!("  {k}: rust {g:?} gambas {q:.4}");
                n += 1;
            }
        }
        for r in &b.rows {
            let k = format!("{}|{}", r.group, r.item);
            if !saved.iter().any(|s| s.0 == k) {
                println!("  extra {k} {:.4}", r.qty);
                n += 1;
            }
        }
        println!("{n} differences");
    }
}
