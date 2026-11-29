//! The installations follow what holds them (`Plumbing.Sync`, `Electrical.Sync`), outside the Undo:
//! - a duct runs from its bottom level to its top (`DuctRange`) and counts its access pieces;
//! - a fixture or HVAC unit against a wall, and an electrical box on a wall or a slab, keep a signature of their host
//!   and their own data (`Sign`): if it changed they go where their data say; if it didn't but they are elsewhere,
//!   they were moved (Move, a grip) and take their new place on that wall, or on the nearest one if they went far;
//! - a conduit or HVAC line keeps its ends on its boxes and, automatic, finds its way again;
//! - each says its problem.

use glam::{DVec2, DVec3};
use sumi_file::data::{ConduitData, DuctData, ElecBoxData, ElementData, PlumbFixData, WallData};
use sumi_file::{Entity, Project};

use crate::doc::Doc;
use crate::route::{in_slab, slab_y, wall_point, Router};

const NODE_TOL: f64 = 0.001;
const EPS: f64 = 1e-6;
/// More curves or metres than this between two boxes is a conduit's problem (`Electrical.MaxCurves`, `MaxRun`)
const MAX_CURVES: i64 = 3;
const MAX_RUN: f64 = 12.0;
/// A stack in a duct needs an access piece every so many floors (`Plumbing.AccessEvery`)
const ACCESS_EVERY: usize = 3;
/// How far a duct rises over the highest level (`cadDuct.RoofRise`)
const ROOF_RISE: f64 = 0.5;

/// Gambas' `CStr(Round(x, -k))`
fn rnd(x: f64, k: i32) -> String {
    let f = 10f64.powi(k);
    format!("{}", (x * f).round() / f + 0.0)
}

fn pts(e: &Entity) -> Vec<DVec3> {
    e.points().map(DVec3::from).collect()
}

fn frame(w: &Entity) -> Option<(DVec3, DVec2, f64)> {
    crate::tools::wall_frame(w)
}

/// What the syncs need of the tables, owned so the entities can change meanwhile: each wall type's core and side
/// thicknesses, each floor type's top layers' thickness
pub(crate) struct Types {
    walls: std::collections::HashMap<String, (f64, f64, f64)>,
    floors: std::collections::HashMap<String, f64>,
}

impl Types {
    fn new(p: &Project) -> Types {
        let ctx = sumi_geom::Ctx::new(p);
        let walls = p.wall_types.iter().filter_map(|t| Some((t.name.clone(), sumi_geom::walls::type_thickness(&ctx, &t.name)?))).collect();
        let floors = ctx
            .floor_types
            .iter()
            .map(|(name, (top, _))| (name.to_string(), sumi_geom::floors::layers_of(&ctx, top).iter().filter_map(|n| ctx.coats.get(n)).map(|c| c.0).sum::<f64>()))
            .collect();
        Types { walls, floors }
    }
}

fn face_offset(ty: &Types, w: &WallData, side: &str) -> f64 {
    match ty.walls.get(&w.type_name) {
        Some(&(core, a, b)) => core / 2.0 + if side == "B" { b } else { a },
        None => 0.1,
    }
}

fn by_id<'a>(ents: &'a [Entity], index: &std::collections::HashMap<String, usize>, id: &str) -> Option<&'a Entity> {
    index.get(id).map(|&i| &ents[i])
}

fn index_of(ents: &[Entity]) -> std::collections::HashMap<String, usize> {
    ents.iter().enumerate().map(|(i, e)| (e.id.clone(), i)).collect()
}

fn pts_sign(e: &Entity) -> String {
    e.points().map(|p| format!("{},{},{}", rnd(p[0], 4), rnd(p[1], 4), rnd(p[2], 4))).collect::<Vec<_>>().join(":")
}

/// What a conduit's way depends on: the walls standing at each height, and for all the slabs, the ducts (shafts) and
/// the types
struct Stamps {
    walls: std::collections::HashMap<i64, String>,
    common: String,
}

impl Stamps {
    fn new(p: &Project, ents: &[Entity]) -> Stamps {
        use std::fmt::Write;
        let mut walls: std::collections::HashMap<i64, String> = Default::default();
        let mut common = String::new();
        for e in ents {
            match e.element() {
                Some(ElementData::Wall(w)) => {
                    let Some(q) = e.points().next() else { continue };
                    let s = walls.entry((q[1] * 1000.0).round() as i64).or_default();
                    let _ = write!(s, "{}{}{}{};{};", e.id, w.type_name, w.openings, w.sign, pts_sign(e));
                }
                Some(ElementData::Slab(sd)) => {
                    let _ = write!(common, "{}{}{};{};", e.id, sd.thickness, sd.hang, pts_sign(e));
                }
                Some(ElementData::Duct(dd)) => {
                    let _ = write!(common, "{}{}{}x{};{};", e.id, dd.usage, dd.width, dd.depth, pts_sign(e));
                }
                _ => {}
            }
        }
        for t in &p.opening_types {
            let _ = write!(common, "{}{}x{};", t["Name"], t["Width"], t["Height"]);
        }
        for t in &p.wall_types {
            let _ = write!(common, "{}{}{}{};", t.name, t.thickness, t.finish_a, t.finish_b);
        }
        Stamps { walls, common }
    }

    fn at(&self, y: f64) -> &str {
        self.walls.get(&((y * 1000.0).round() as i64)).map(|s| s.as_str()).unwrap_or("")
    }
}

/// A conduit end's signature: its place and what holds it
fn end_sign(e: &Entity) -> String {
    let extra = match e.element() {
        Some(ElementData::ElecBox(b)) => format!("{}{}{}{}", b.host, b.side, rnd(b.along, 4), rnd(b.height, 4)),
        Some(ElementData::PlumbFix(f)) => format!("{}{}{}{}{}", f.wall, f.side, rnd(f.along, 4), f.kind, rnd(f.lift, 4)),
        _ => String::new(),
    };
    format!("{}:{}:{extra}", e.id, pts_sign(e))
}

/// What a sync reads many times, decoded once: ids, slabs and walls (these don't change during a sync)
struct Pre {
    index: std::collections::HashMap<String, usize>,
    slabs: Vec<(usize, sumi_file::data::SlabData)>,
    walls: Vec<(usize, WallData)>,
}

impl Pre {
    fn new(ents: &[Entity]) -> Pre {
        let mut slabs = Vec::new();
        let mut walls = Vec::new();
        for (i, e) in ents.iter().enumerate() {
            match e.entity.as_str() {
                "SLAB" => {
                    if let Some(ElementData::Slab(s)) = e.element() {
                        slabs.push((i, s));
                    }
                }
                "WALL" => {
                    if let Some(ElementData::Wall(w)) = e.element() {
                        walls.push((i, w));
                    }
                }
                _ => {}
            }
        }
        Pre { index: index_of(ents), slabs, walls }
    }
}

fn is_hvac_line(system: &str) -> bool {
    matches!(system, "refrigerant" | "condensate" | "heating")
}

/// `Electrical.Size`: width, tall, depth
fn box_size(b: &ElecBoxData) -> [f64; 3] {
    let low = !b.system.is_empty() && b.system != "power";
    let v = if low { crate::tools::low_values(&b.kind) } else { crate::tools::box_values(&b.kind) };
    [if b.width > 0.0 { b.width } else { v.0 }, if b.tall > 0.0 { b.tall } else { v.1 }, if b.depth > 0.0 { b.depth } else { v.2 }]
}

/// `Plumbing.Size`: width, depth, height
fn fix_size(f: &PlumbFixData) -> [f64; 3] {
    let v = sumi_geom::fixtures::kind_values(&f.kind);
    [if f.width > 0.0 { f.width } else { v.0 }, if f.depth > 0.0 { f.depth } else { v.1 }, if f.height > 0.0 { f.height } else { v.2 }]
}

fn wall_sign(ctx: &Types, h: &Entity, wd: &WallData, side: &str) -> String {
    let mut a: Vec<String> = pts(h).iter().map(|p| format!("{},{},{}", rnd(p.x, 4), rnd(p.y, 4), rnd(p.z, 4))).collect();
    a.push(rnd(face_offset(ctx, wd, side), 4));
    format!("{}:{side}:{}", h.id, a.join(";"))
}

/// `Electrical.SignOf`
fn box_sign(ctx: &Types, h: &Entity, b: &ElecBoxData) -> String {
    match h.element() {
        Some(ElementData::Wall(wd)) => format!("{};{},{}", wall_sign(ctx, h, &wd, &b.side), rnd(b.along, 5), rnd(b.height, 5)),
        _ => {
            let a: Vec<String> = pts(h).iter().map(|p| format!("{},{},{}", rnd(p.x, 4), rnd(p.y, 4), rnd(p.z, 4))).collect();
            format!("{}:{}:{}", h.id, b.side, a.join(";"))
        }
    }
}

/// `Plumbing.SignOf`
fn fix_sign(ctx: &Types, w: &Entity, wd: &WallData, f: &PlumbFixData) -> String {
    let mut s = format!("{};{}", wall_sign(ctx, w, wd, &f.side), rnd(f.along, 5));
    for v in fix_size(f) {
        s += &format!(";{v}");
    }
    s
}

/// The nearest wall to p within `max` of its line, at whose height p is (`Electrical.FindHost` for walls): it and
/// the side p falls on
fn find_wall(router: &Router, ents: &[Entity], pre: &Pre, p: DVec3, max: f64) -> Option<(usize, String)> {
    let mut best: Option<(f64, usize, String)> = None;
    for (i, wd) in &pre.walls {
        let (i, o) = (*i, &ents[*i]);
        let Some((f, u, l)) = frame(o) else { continue };
        if p.y < f.y - 0.01 {
            continue;
        }
        let q = DVec2::new(p.x - f.x, p.z - f.z);
        let (s, n) = (q.dot(u), u.perp_dot(q));
        if s < -0.02 || s > l + 0.02 || n.abs() > max || best.as_ref().is_some_and(|b| n.abs() >= b.0) {
            continue;
        }
        if p.y > f.y + router.head_at(o, wd, s) + 0.01 {
            continue;
        }
        best = Some((n.abs(), i, if n < 0.0 { "B".into() } else { "A".into() }));
    }
    best.map(|b| (b.1, b.2))
}

/// Along and height of p on wall w, and its side (`Attach`)
fn attach(w: &Entity, p: DVec3) -> Option<(f64, f64, String)> {
    let (f, u, _) = frame(w)?;
    let q = DVec2::new(p.x - f.x, p.z - f.z);
    Some((q.dot(u), p.y - f.y, if u.perp_dot(q) < 0.0 { "B".into() } else { "A".into() }))
}

/// The finished floor under x, z near height y (`Plumbing.FloorTop`)
fn floor_top(ctx: &Types, ents: &[Entity], pre: &Pre, x: f64, y: f64, z: f64) -> f64 {
    let mut best: Option<(f64, &Entity, &sumi_file::data::SlabData)> = None;
    for (i, s) in &pre.slabs {
        let o = &ents[*i];
        if !in_slab(o, x, z) {
            continue;
        }
        let f = (slab_y(o, s, x, z, "top") - y).abs();
        if f >= best.as_ref().map(|b| b.0).unwrap_or(0.5) {
            continue;
        }
        best = Some((f, o, s));
    }
    let Some((_, o, s)) = best else { return y };
    slab_y(o, s, x, z, "top") + ctx.floors.get(&s.floor_type).copied().unwrap_or(0.0)
}

/// The bottom of the slab over a point (`Plumbing.CeilingAt`): 0 if none
fn ceiling_at(ents: &[Entity], pre: &Pre, x: f64, y: f64, z: f64) -> f64 {
    let mut best = 0.0;
    for (i, s) in &pre.slabs {
        let o = &ents[*i];
        if !in_slab(o, x, z) {
            continue;
        }
        let b = slab_y(o, s, x, z, "bottom");
        if b > y + 0.5 && (best == 0.0 || b < best) {
            best = b;
        }
    }
    best
}

fn on_ceiling(kind: &str) -> bool {
    matches!(kind, "cassette" | "ducted" | "diffuser")
}

fn heading(nx: f64, nz: f64) -> f64 {
    let a = nx.atan2(nz).to_degrees();
    if a.abs() < 1e-12 { 0.0 } else { a }
}

fn round5(x: f64) -> f64 {
    (x * 1e5).round() / 1e5 + 0.0
}

/// `Plumbing.BaseOf`
fn base_of(f: &PlumbFixData) -> f64 {
    if f.lift != 0.0 {
        return f.lift;
    }
    if on_ceiling(&f.kind) && f.base != 0.0 {
        return f.base;
    }
    sumi_geom::fixtures::kind_values(&f.kind).3
}

/// Where a fixture's data put it (`Plumbing.Place`)
fn place_fix(ctx: &Types, ents: &[Entity], pre: &Pre, p0: DVec3, f: &mut PlumbFixData) -> DVec3 {
    let index = &pre.index;
    let mut p = p0;
    let a = fix_size(f);
    if let Some(w) = wall_of(ents, index, f) {
        if let (Some((_, u, _)), Some(ElementData::Wall(wd))) = (frame(w), w.element()) {
            let sign = if f.side == "B" { -1.0 } else { 1.0 };
            let off = face_offset(ctx, &wd, &f.side) + a[1] / 2.0;
            p = wall_point(w, f.along, 0.0, sign * off);
            f.rotation = heading(-u.y * sign, u.x * sign);
        }
    }
    p.y = floor_top(ctx, ents, pre, p.x, p.y, p.z);
    let mut off = 0.0;
    if on_ceiling(&f.kind) && f.lift == 0.0 {
        let c = ceiling_at(ents, pre, p.x, p.y, p.z);
        if c > 0.0 {
            off = c - a[2] - p.y;
        }
    }
    f.base = round5(off);
    f.base = round5(base_of(f));
    (f.x, f.y, f.z) = (round5(p.x), round5(p.y), round5(p.z));
    p
}

fn wall_of<'a>(ents: &'a [Entity], index: &std::collections::HashMap<String, usize>, f: &PlumbFixData) -> Option<&'a Entity> {
    if f.wall.is_empty() || f.wall.eq_ignore_ascii_case("none") {
        return None;
    }
    by_id(ents, index, &f.wall).filter(|w| w.entity == "WALL")
}

/// The levels sorted by elevation
fn levels(p: &Project) -> Vec<(String, f64)> {
    let mut l: Vec<(String, f64)> = p.levels.iter().map(|l| (l.name.clone(), l.elevation)).collect();
    l.sort_by(|a, b| a.1.total_cmp(&b.1));
    l
}

/// From where to where a duct runs (`Plumbing.DuctRange`)
fn duct_range(lv: &[(String, f64)], d: &DuctData, e: &Entity) -> (f64, f64) {
    let q = pts(e);
    if lv.is_empty() {
        return (q[0].y, q[q.len() - 1].y);
    }
    let mut y0 = lv[0].1;
    let mut y1 = lv[lv.len() - 1].1 + ROOF_RISE;
    if let Some(l) = lv.iter().find(|l| l.0 == d.bottom && !d.bottom.is_empty()) {
        y0 = l.1;
    }
    if let Some((k, l)) = lv.iter().enumerate().find(|(_, l)| l.0 == d.top && !d.top.is_empty()) {
        y1 = l.1 + if k == lv.len() - 1 { ROOF_RISE } else { 0.0 };
    }
    (y0, y1)
}

/// Runs the syncs; the indices of what changed.
pub fn sync(d: &mut Doc) -> Vec<usize> {
    let mut changed = Vec::new();
    changed.extend(sync_plumbing(d));
    changed.extend(sync_electrical(d));
    changed.extend(sync_air(d));
    changed.sort_unstable();
    changed.dedup();
    changed
}

fn set(d: &mut Doc, i: usize, p: Option<Vec<DVec3>>, data: ElementData, out: &mut Vec<usize>) {
    let e = &mut d.entities_mut()[i];
    if let Some(p) = p {
        e.pts = p.iter().flat_map(|v| [v.x, v.y, v.z]).collect();
    }
    e.set_element(&data);
    out.push(i);
}

fn sync_plumbing(d: &mut Doc) -> Vec<usize> {
    let mut out = Vec::new();
    let lv = levels(&d.project);
    // the ducts
    let ducts: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "DUCT" && !e.id.contains('~')).map(|(i, _)| i).collect();
    for i in ducts {
        let e = &d.entities()[i];
        let Some(ElementData::Duct(mut dd)) = e.element() else { continue };
        let q = pts(e);
        if q.len() < 2 {
            continue;
        }
        let (y0, y1) = duct_range(&lv, &dd, e);
        let mut np = None;
        if (q[0].y - y0).abs() > 1e-9 || (q[1].y - y1).abs() > 1e-9 || (q[1].x - q[0].x).abs() > 1e-9 || (q[1].z - q[0].z).abs() > 1e-9 {
            np = Some(vec![DVec3::new(q[0].x, y0, q[0].z), DVec3::new(q[0].x, y1, q[0].z)]);
        }
        let crossed = lv.iter().filter(|l| l.1 >= y0 - NODE_TOL && l.1 <= y1 + NODE_TOL).count();
        let n = (crossed / ACCESS_EVERY) as i64;
        let old = dd.clone();
        dd.accesses = n;
        if np.is_some() || dd != old {
            set(d, i, np, ElementData::Duct(dd), &mut out);
        }
    }
    // the fixtures: where they go
    let fixes: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "PLUMBFIX" && !e.id.contains('~')).map(|(i, _)| i).collect();
    if fixes.is_empty() {
        return out;
    }
    // a fixture with a real model takes the model's size (the user's choice: plans, clashes and fits see the product)
    let sized: Vec<(usize, PlumbFixData)> = {
        let mut ctx = sumi_geom::Ctx::new(&d.project);
        ctx.project_dir = d.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf());
        fixes
            .iter()
            .filter_map(|&i| {
                let e = &d.entities()[i];
                let Some(ElementData::PlumbFix(mut f)) = e.element() else { return None };
                let (m, scale) = ctx.fixture_model(e, &f.kind)?;
                let z = m.size() * scale;
                let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
                if same(f.width, z.x) && same(f.depth, z.z) && same(f.height, z.y) {
                    return None;
                }
                (f.width, f.depth, f.height) = (z.x, z.z, z.y);
                Some((i, f))
            })
            .collect()
    };
    for (i, f) in sized {
        set(d, i, None, ElementData::PlumbFix(f), &mut out);
    }
    let ctx0 = Types::new(&d.project);
    let pre = Pre::new(d.entities());
    let index = &pre.index;
    for &i in &fixes {
        let (np, nd) = {
            let ents = d.entities();
            let e = &ents[i];
            let Some(ElementData::PlumbFix(mut f)) = e.element() else { continue };
            let old = f.clone();
            // without a point yet (ADD by wall and along): it gets one (`Place`)
            let none = pts(e).is_empty();
            let p_old = match pts(e).first().copied() {
                Some(q) => q,
                None => match wall_of(ents, index, &f).and_then(|w| pts(w).first().copied()) {
                    Some(q) => q,
                    None => continue,
                },
            };
            if let Some(w) = wall_of(ents, index, &f) {
                let Some(ElementData::Wall(wd)) = w.element() else { continue };
                if f.sign == fix_sign(&ctx0, w, &wd, &f) {
                    let mut g = f.clone();
                    let p_new = place_fix(&ctx0, ents, &pre, p_old, &mut g);
                    if DVec2::new(p_old.x - p_new.x, p_old.z - p_new.z).length() > NODE_TOL {
                        // the wall didn't change and the fixture isn't where its data say: it was moved
                        let router = Router::new(&d.project, ents);
                        let q = DVec3::new(p_old.x, p_old.y + 0.05, p_old.z);
                        match find_wall(&router, ents, &pre, q, fix_size(&f)[1] / 2.0 + 0.6) {
                            Some((w2, side)) => {
                                if let Some((along, _, _)) = attach(&ents[w2], p_old) {
                                    f.wall = ents[w2].id.clone();
                                    f.along = along;
                                    f.side = side;
                                }
                            }
                            None if crate::pipes::is_sanitary(&f.kind) => {
                                if let Some((along, _, _)) = attach(w, p_old) {
                                    f.along = along;
                                }
                            }
                            None => f.wall = "none".into(),
                        }
                    }
                }
            }
            let p = place_fix(&ctx0, ents, &pre, p_old, &mut f);
            f.sign = match wall_of(ents, index, &f) {
                Some(w) => match w.element() {
                    Some(ElementData::Wall(wd)) => fix_sign(&ctx0, w, &wd, &f),
                    _ => String::new(),
                },
                None => String::new(),
            };
            let moved = none || p.distance(p_old) > 1e-9;
            if !moved && f == old {
                continue;
            }
            (moved.then_some(vec![p]), f)
        };
        set(d, i, np, ElementData::PlumbFix(nd), &mut out);
    }
    // their problems, with everything in place
    let probs: Vec<(usize, String)> = {
        let ents = d.entities();
        let router = Router::new(&d.project, ents);
        // every fixture and duct, decoded once
        let all_fix: Vec<(usize, PlumbFixData)> = ents.iter().enumerate().filter_map(|(i, e)| match e.element() {
            Some(ElementData::PlumbFix(f)) if e.entity == "PLUMBFIX" => Some((i, f)),
            _ => None,
        }).collect();
        let all_ducts: Vec<(usize, DuctData)> = ents.iter().enumerate().filter_map(|(i, e)| match e.element() {
            Some(ElementData::Duct(dd)) if e.entity == "DUCT" => Some((i, dd)),
            _ => None,
        }).collect();
        all_fix
            .iter()
            .filter(|(i, _)| fixes.contains(i))
            .filter_map(|(i, f)| {
                let i = *i;
                let p = fix_problem(&router, ents, index, i, f, &all_fix, &all_ducts);
                (p != f.problem).then_some((i, p))
            })
            .collect()
    };
    for (i, p) in probs {
        let Some(ElementData::PlumbFix(mut f)) = d.entities()[i].element() else { continue };
        f.problem = p;
        set(d, i, None, ElementData::PlumbFix(f), &mut out);
    }
    out
}

/// A fixture's corners in plan (`Plumbing.Footprint`): width across its heading, depth along it
fn footprint(p: DVec3, f: &PlumbFixData) -> Vec<DVec2> {
    let a = fix_size(f);
    sumi_geom::holes::rect_corners(p.x, p.z, a[0], a[1], f.rotation)
}

fn quads_overlap(a: &[DVec2], b: &[DVec2]) -> bool {
    // separating axes of two convex quads
    for poly in [a, b] {
        for k in 0..poly.len() {
            let e = poly[(k + 1) % poly.len()] - poly[k];
            let n = DVec2::new(-e.y, e.x);
            let (a0, a1) = a.iter().map(|p| p.dot(n)).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
            let (b0, b1) = b.iter().map(|p| p.dot(n)).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
            if a1 <= b0 + 1e-9 || b1 <= a0 + 1e-9 {
                return false;
            }
        }
    }
    true
}

/// `Plumbing.Problem` (without the HVAC outdoor-unit check yet)
fn fix_problem(router: &Router, ents: &[Entity], index: &std::collections::HashMap<String, usize>, i: usize, f: &PlumbFixData, all_fix: &[(usize, PlumbFixData)], all_ducts: &[(usize, DuctData)]) -> String {
    let e = &ents[i];
    let a = fix_size(f);
    let hvac = crate::app::tabs::is_hvac_kind(&f.kind);
    let why = crate::checks::outdoor_problem(ents, f);
    if !why.is_empty() {
        return why;
    }
    if let Some(w) = wall_of(ents, index, f) {
        if f.side != "A" && f.side != "B" {
            return "Against a wall its side is A or B".into();
        }
        let Some(ElementData::Wall(wd)) = w.element() else { return String::new() };
        let y0 = (if hvac { base_of(f) } else { sumi_geom::fixtures::kind_values(&f.kind).3 }).max(0.0);
        let y1 = (y0 + 0.1).max((y0 + a[2]).min(router.head_at(w, &wd, f.along)));
        if let Some(why) = router.wall_fits(w, &wd, f.along - a[0] / 2.0, f.along + a[0] / 2.0, y0, y1) {
            return format!("It doesn't fit against wall {}: {why}", w.id);
        }
    } else {
        if !f.wall.is_empty() && !f.wall.eq_ignore_ascii_case("none") {
            return format!("Its wall is gone ({})", f.wall);
        }
        if crate::pipes::is_sanitary(&f.kind) {
            return format!("A {} stands against a wall: its pipes run inside it, never in the floor", crate::app::tabs::kind_title(&f.kind, "").to_lowercase());
        }
    }
    let Some(p) = pts(e).first().copied() else { return String::new() };
    let fq = footprint(p, f);
    for (j, g) in all_fix {
        let o = &ents[*j];
        if o.id == e.id {
            continue;
        }
        let Some(q) = pts(o).first().copied() else { continue };
        if (q.y - p.y).abs() > 1.0 {
            continue;
        }
        if hvac || crate::app::tabs::is_hvac_kind(&g.kind) {
            let (be, bo) = (base_of(f), base_of(g));
            if be >= bo + fix_size(g)[2] - 1e-6 || bo >= be + a[2] - 1e-6 {
                continue;
            }
        }
        if quads_overlap(&fq, &footprint(q, g)) {
            return format!("It overlaps {} {}", crate::app::tabs::kind_title(&g.kind, "").to_lowercase(), o.id);
        }
    }
    for (j, dd) in all_ducts {
        let q = pts(&ents[*j]);
        if q.len() < 2 {
            continue;
        }
        let (y0, y1) = (q[0].y.min(q[1].y), q[0].y.max(q[1].y));
        if p.y < y0 - 0.5 || p.y > y1 {
            continue;
        }
        if quads_overlap(&fq, &sumi_geom::holes::rect_corners(q[0].x, q[0].z, dd.width, dd.depth, dd.rotation)) {
            return format!("It is over duct {}", ents[*j].id);
        }
    }
    String::new()
}

fn sync_electrical(d: &mut Doc) -> Vec<usize> {
    let mut out = Vec::new();
    let boxes: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "ELECBOX" && !e.id.contains('~')).map(|(i, _)| i).collect();
    let ctx0 = Types::new(&d.project);
    let pre = Pre::new(d.entities());
    let index = &pre.index;
    for &i in &boxes {
        let (np, nb) = {
            let ents = d.entities();
            let e = &ents[i];
            let Some(ElementData::ElecBox(mut b)) = e.element() else { continue };
            let old = b.clone();
            let Some(mut h) = by_id(ents, index, &b.host).filter(|h| matches!(h.entity.as_str(), "WALL" | "SLAB")) else { continue };
            let none = pts(e).is_empty();
            let Some(p_old) = pts(e).first().copied().or_else(|| pts(h).first().copied()) else { continue };
            let mut sign = box_sign(&ctx0, h, &b);
            if let Some(ElementData::Wall(wd)) = h.element() {
                let sgn = if b.side == "B" { -1.0 } else { 1.0 };
                let p_new = wall_point(h, b.along, b.height, sgn * face_offset(&ctx0, &wd, &b.side));
                if b.sign == sign && p_old.distance(p_new) > NODE_TOL {
                    // the wall didn't change and the box isn't where its data say: it was moved
                    let (f, u, l) = frame(h).unwrap();
                    let n = (-(p_old.x - f.x) * u.y + (p_old.z - f.z) * u.x).abs();
                    let ds = (p_old.x - p_new.x) * u.x + (p_old.z - p_new.z) * u.y;
                    let mut h2 = None;
                    if n > face_offset(&ctx0, &wd, &b.side) + 0.3 || b.along + ds < -0.3 || b.along + ds > l + 0.3 {
                        let router = Router::new(&d.project, ents);
                        h2 = find_wall(&router, ents, &pre, p_old, 0.6).map(|x| x.0);
                    }
                    let (target, side) = match h2 {
                        Some(w2) if ents[w2].id != h.id => (&ents[w2], true),
                        _ => (h, n > 1e-4),
                    };
                    if let Some((along, height, s)) = attach(target, p_old) {
                        b.host = target.id.clone();
                        b.along = along;
                        b.height = height;
                        if side {
                            b.side = s;
                        }
                    }
                    h = target;
                    sign = box_sign(&ctx0, h, &b);
                }
            } else if !in_slab(h, p_old.x, p_old.z) {
                // off its slab: the one there at its face's height
                for (k, s) in &pre.slabs {
                    let o = &ents[*k];
                    if o.id == h.id || !in_slab(o, p_old.x, p_old.z) {
                        continue;
                    }
                    if (slab_y(o, s, p_old.x, p_old.z, "bottom") - p_old.y).abs() < 0.5 || (slab_y(o, s, p_old.x, p_old.z, "top") - p_old.y).abs() < 0.5 {
                        b.host = o.id.clone();
                        h = o;
                        sign = box_sign(&ctx0, h, &b);
                        break;
                    }
                }
            }
            // Place
            let p = match h.element() {
                Some(ElementData::Wall(wd)) => wall_point(h, b.along, b.height, if b.side == "B" { -1.0 } else { 1.0 } * face_offset(&ctx0, &wd, &b.side)),
                Some(ElementData::Slab(s)) => DVec3::new(p_old.x, slab_y(h, &s, p_old.x, p_old.z, if b.side == "top" { "top" } else { "bottom" }), p_old.z),
                _ => p_old,
            };
            b.sign = sign;
            let moved = none || p.distance(p_old) > 1e-9;
            if !moved && b == old {
                continue;
            }
            (moved.then_some(vec![p]), b)
        };
        set(d, i, np, ElementData::ElecBox(nb), &mut out);
    }
    // the conduits, and every box's and conduit's problem
    let conduits: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "CONDUIT" && !e.id.contains('~')).map(|(i, _)| i).collect();
    if boxes.is_empty() && conduits.is_empty() {
        return out;
    }
    let mut todo: Vec<(usize, Option<Vec<DVec3>>, ElementData)> = Vec::new();
    let signs = d.conduit_signs.take();
    let mut new_signs: std::collections::HashMap<String, String> = Default::default();
    {
        let ents = d.entities();
        let router = Router::new(&d.project, ents);
        let stamps = Stamps::new(&d.project, ents);
        let all_boxes: Vec<(usize, ElecBoxData)> = ents
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e.element() {
                Some(ElementData::ElecBox(b)) => Some((i, b)),
                _ => None,
            })
            .collect();
        for &i in &boxes {
            let Some(ElementData::ElecBox(mut b)) = ents[i].element() else { continue };
            let p = box_problem(&router, ents, index, i, &b, &all_boxes);
            if p != b.problem {
                b.problem = p;
                todo.push((i, None, ElementData::ElecBox(b)));
            }
        }
        for &i in &conduits {
            let e = &ents[i];
            let Some(ElementData::Conduit(mut c)) = e.element() else { continue };
            let old = c.clone();
            let cur = pts(e);
            let mut path = cur.clone();
            let mut problem = String::new();
            let end = |id: &str| by_id(ents, index, id).filter(|x| matches!(x.entity.as_str(), "ELECBOX" | "PLUMBFIX"));
            match (end(&c.from_id), end(&c.to_id)) {
                (Some(a), Some(b)) => {
                    if c.auto != 0 {
                        // the way again only when what it depends on changed (routing is costly)
                        let base = |x: &Entity| {
                            let host = match x.element() {
                                Some(ElementData::ElecBox(bx)) => bx.host,
                                Some(ElementData::PlumbFix(f)) => f.wall,
                                _ => String::new(),
                            };
                            by_id(ents, index, &host).and_then(|h| h.points().next()).map(|q| q[1]).unwrap_or_else(|| pts(x).first().map(|p| p.y).unwrap_or(0.0))
                        };
                        let sign = format!("{}|{}|{}|{}|{}|{}", c.system, end_sign(a), end_sign(b), stamps.at(base(a)), stamps.at(base(b)), stamps.common);
                        let known = signs.as_ref().map(|m| m.get(&e.id) == Some(&sign));
                        match known {
                            // the first sync: the saved way stands
                            None => {
                                new_signs.insert(e.id.clone(), sign);
                            }
                            Some(true) if cur.len() >= 2 => {
                                new_signs.insert(e.id.clone(), sign);
                            }
                            _ => match router.route(a, b, "auto") {
                                Ok(p) => {
                                    path = p;
                                    new_signs.insert(e.id.clone(), sign);
                                }
                                Err(why) => problem = why,
                            },
                        }
                    }
                    if path.len() >= 2 {
                        let n = path.len() - 1;
                        path[0] = router.anchor(a);
                        path[n] = router.anchor(b);
                    }
                }
                (a, _) => problem = format!("Its box is gone ({})", if a.is_some() { &c.to_id } else { &c.from_id }),
            }
            crate::route::derive(&mut c, &path);
            if problem.is_empty() {
                if let (Some(a), Some(b)) = (end(&c.from_id), end(&c.to_id)) {
                    problem = crate::checks::join_problem(a, b);
                }
            }
            if problem.is_empty() && !is_hvac_line(&c.system) {
                let low = !c.system.is_empty() && c.system != "power";
                let what = if low { "a pass box" } else { "a distribution box" };
                if c.curves > MAX_CURVES {
                    problem = format!("{} curves between two boxes (more than {MAX_CURVES}): add {what}", c.curves);
                } else if c.length > MAX_RUN + EPS {
                    problem = format!("{:.2} m between two boxes (more than {MAX_RUN}): add {what}", c.length);
                }
            }
            if problem.is_empty() {
                problem = fill_problem(&c);
            }
            c.problem = problem;
            let same = path.len() == cur.len() && path.iter().zip(&cur).all(|(x, y)| x.distance(*y) <= 1e-9);
            if !same || c != old {
                todo.push((i, (!same).then_some(path), ElementData::Conduit(c)));
            }
        }
    }
    d.conduit_signs = Some(new_signs);
    for (i, p, data) in todo {
        set(d, i, p, data, &mut out);
    }
    out
}

/// Where two segments cross in plan: (t, u) along each, or None when parallel (`AirDucts.Cross2D`)
fn cross2d(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> Option<(f64, f64)> {
    let (rx, rz, sx, sz) = (b.x - a.x, b.z - a.z, d.x - c.x, d.z - c.z);
    let den = rx * sz - rz * sx;
    if den.abs() < 1e-9 {
        return None;
    }
    Some((((c.x - a.x) * sz - (c.z - a.z) * sx) / den, ((c.x - a.x) * rz - (c.z - a.z) * rx) / den))
}

fn point_segment(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let (pa, ab) = (DVec2::new(p.x - a.x, p.z - a.z), DVec2::new(b.x - a.x, b.z - a.z));
    let l2 = ab.length_squared();
    if l2 < 1e-12 {
        return pa.length();
    }
    let t = (pa.dot(ab) / l2).clamp(0.0, 1.0);
    (pa - ab * t).length()
}

/// What an air duct cuts (`AirDucts.Cuts`): walls, slabs, then beams and columns
fn air_cuts(p: &Project, ents: &[Entity], holes: &sumi_geom::holes::Holes, e: &Entity, d: &sumi_file::data::AirDuctData) -> (Vec<String>, Vec<String>, Vec<String>) {
    let q = pts(e);
    let size = if d.shape == "round" { [d.width, d.width] } else { [d.width, d.height] };
    let hh = size[1] / 2.0;
    let (mut all, mut beams, mut cols) = (Vec::new(), Vec::new(), Vec::new());
    for o in ents {
        if o.id.contains('~') {
            continue;
        }
        let op = pts(o);
        match o.entity.as_str() {
            "WALL" => {
                let Some((f, u, l)) = frame(o) else { continue };
                let (w0, w1) = (f, DVec3::new(f.x + u.x * l, f.y, f.z + u.y * l));
                let hit = q.windows(2).any(|s| {
                    let (a, b) = (s[0], s[1]);
                    let ls = DVec2::new(b.x - a.x, b.z - a.z).length();
                    if ls < 1e-6 {
                        return false;
                    }
                    let Some((t, k)) = cross2d(a, b, w0, w1) else { return false };
                    if !(-1e-6..=1.0 + 1e-6).contains(&t) || !(-1e-6..=1.0 + 1e-6).contains(&k) {
                        return false;
                    }
                    if (((b.x - a.x) * u.y - (b.z - a.z) * u.x) / ls).abs() < 0.05 {
                        return false;
                    }
                    let y = a.y + (b.y - a.y) * t - f.y;
                    y + hh > 0.0 && y < 20.0
                });
                if hit {
                    all.push(o.id.clone());
                }
            }
            "SLAB" => {
                if op.len() < 4 {
                    continue;
                }
                let quads = holes.of_slab_by_kind(&op).into_iter().find(|k| k.0 == 3).map(|k| k.1).unwrap_or_default();
                let y = op[0].y;
                let hit = quads.iter().any(|c| {
                    let (cx, cz) = ((c[0].x + c[1].x) / 2.0, (c[0].y + c[2].y) / 2.0);
                    q.windows(2).any(|s| {
                        let (a, b) = (s[0], s[1]);
                        if (b.y - a.y).abs() < 0.05 || (a.y - y) * (b.y - y) > 0.0 {
                            return false;
                        }
                        let t = (y - a.y) / (b.y - a.y);
                        (a.x + (b.x - a.x) * t - cx).abs() < 1e-6 && (a.z + (b.z - a.z) * t - cz).abs() < 1e-6
                    })
                });
                if hit {
                    all.push(o.id.clone());
                }
            }
            "BEAM" | "COLUMN" => {
                let Some(ElementData::Member(m)) = o.element() else { continue };
                let Some(sc) = p.sections.iter().find(|x| x.name == m.section) else { continue };
                if op.len() < 2 {
                    continue;
                }
                for s in q.windows(2) {
                    let (a, b) = (s[0], s[1]);
                    if o.entity == "BEAM" {
                        let Some((t, k)) = cross2d(a, b, op[0], op[1]) else { continue };
                        if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&k) {
                            continue;
                        }
                        let y = a.y + (b.y - a.y) * t;
                        let mut y1 = op[0].y + (op[1].y - op[0].y) * k;
                        let y0 = if m.hang != 0 {
                            y1 - sc.h
                        } else {
                            y1 += sc.h / 2.0;
                            y1 - sc.h
                        };
                        if y + hh > y0 + 1e-6 && y - hh < y1 - 1e-6 && !beams.contains(&o.id) {
                            beams.push(o.id.clone());
                        }
                    } else {
                        if point_segment(op[0], a, b) >= sc.b.max(sc.h) / 2.0 + size[0] / 2.0 - 1e-6 {
                            continue;
                        }
                        let (y0, y1) = (op[0].y.min(op[1].y), op[0].y.max(op[1].y));
                        if a.y.max(b.y) + hh > y0 + 1e-6 && a.y.min(b.y) - hh < y1 - 1e-6 && !cols.contains(&o.id) {
                            cols.push(o.id.clone());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (all, beams, cols)
}

/// The air ducts' counts, what they cut and their warning (`AirDucts.Sync`)
fn sync_air(d: &mut Doc) -> Vec<usize> {
    let mut out = Vec::new();
    let mut todo = Vec::new();
    {
        let ents = d.entities();
        if !ents.iter().any(|e| e.entity == "AIRDUCT") {
            return out;
        }
        let holes = sumi_geom::holes::Holes::new(ents);
        for (i, e) in ents.iter().enumerate() {
            if e.entity != "AIRDUCT" || e.id.contains('~') {
                continue;
            }
            let Some(ElementData::AirDuct(mut a)) = e.element() else { continue };
            let q = pts(e);
            if q.len() < 2 {
                continue;
            }
            let old = a.clone();
            let len = crate::route::length(&q);
            let size = if a.shape == "round" { [a.width, a.width] } else { [a.width, a.height] };
            a.length = (len * 1e4).round() / 1e4;
            a.area = if a.shape == "round" { (std::f64::consts::PI * size[0] * len * 1e4).round() / 1e4 } else { (2.0 * (size[0] + size[1]) * len * 1e4).round() / 1e4 };
            a.elbows = crate::route::curves(&q);
            let (mut all, beams, cols) = air_cuts(&d.project, ents, &holes, e, &a);
            a.problem = if !cols.is_empty() {
                format!("It goes through column {}: move it", cols.join(", "))
            } else if !beams.is_empty() {
                format!("It cuts beam {}: check the hole with the structure", beams.join(", "))
            } else {
                String::new()
            };
            all.extend(beams);
            all.extend(cols);
            a.cuts = all.join(",");
            if a != old {
                todo.push((i, a));
            }
        }
    }
    for (i, a) in todo {
        set(d, i, None, ElementData::AirDuct(a), &mut out);
    }
    out
}

/// `Wiring.FillProblem`: over 35% of the tube
fn fill_problem(c: &ConduitData) -> String {
    const MAX_FILL: f64 = 35.0;
    if c.fill <= MAX_FILL + 1e-6 {
        return String::new();
    }
    // Wiring.DiameterFor: the smallest tube (inner diameter 0.8 x nominal) the wires fit in
    let g = crate::app::quantities::gstr;
    let area = c.fill / 100.0 * (0.8 * c.diameter / 2.0).powi(2);
    match [16.0, 20.0, 25.0, 32.0, 40.0, 50.0].into_iter().find(|f: &f64| area <= MAX_FILL / 100.0 * (0.8 * f / 2.0).powi(2) + 1e-9) {
        Some(f) => format!("Its wires fill {}% (more than {}%): use {} mm", g(c.fill), g(MAX_FILL), g(f)),
        None => format!("Its wires fill {}% (more than {}%): split them in two conduits", g(c.fill), g(MAX_FILL)),
    }
}

/// `Electrical.Problem`
fn box_problem(router: &Router, ents: &[Entity], index: &std::collections::HashMap<String, usize>, i: usize, b: &ElecBoxData, all: &[(usize, ElecBoxData)]) -> String {
    let e = &ents[i];
    let Some(h) = by_id(ents, index, &b.host).filter(|h| matches!(h.entity.as_str(), "WALL" | "SLAB")) else {
        if !b.host.is_empty() {
            return format!("What held it is gone ({})", b.host);
        }
        return "It is not on a wall or a slab".into();
    };
    let a = box_size(b);
    if let Some(ElementData::Wall(wd)) = h.element() {
        if b.side != "A" && b.side != "B" {
            return "On a wall its side is A or B".into();
        }
        if let Some(why) = router.wall_fits(h, &wd, b.along - a[0] / 2.0, b.along + a[0] / 2.0, b.height - a[1] / 2.0, b.height + a[1] / 2.0) {
            return format!("It doesn't fit in wall {}: {why}", h.id);
        }
    } else {
        if b.side != "top" && b.side != "bottom" {
            return "On a slab its side is bottom (the ceiling) or top".into();
        }
        let Some(p) = pts(e).first().copied() else { return String::new() };
        if !in_slab(h, p.x, p.z) {
            return format!("It falls outside slab {}", h.id);
        }
    }
    let Some(p) = pts(e).first().copied() else { return String::new() };
    for (j, o) in all {
        if *j == i || o.host != b.host || o.side != b.side || b.host.is_empty() {
            continue;
        }
        let fb = box_size(o);
        let clash = if b.side == "A" || b.side == "B" {
            (b.along - o.along).abs() < (a[0] + fb[0]) / 2.0 - EPS && (b.height - o.height).abs() < (a[1] + fb[1]) / 2.0 - EPS
        } else {
            let Some(q) = pts(&ents[*j]).first().copied() else { continue };
            (p.x - q.x).abs() < (a[0] + fb[0]) / 2.0 - EPS && (p.z - q.z).abs() < (a[1] + fb[1]) / 2.0 - EPS
        };
        if clash {
            return format!("It overlaps box {}", ents[*j].id);
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<std::path::PathBuf> {
        let mut v = vec![];
        if let Some(h) = std::env::var_os("HOME") {
            v.push(std::path::PathBuf::from(h).join(".config/sumi-designer/base/base.designer-proj"));
        }
        v.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj"));
        v.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/air.designer-proj"));
        v.into_iter().filter(|p| p.exists()).collect()
    }

    /// A file Gambas synced opens with its boxes, fixtures, ducts, conduits and air ducts as Gambas left them: places,
    /// signatures, problems.
    #[test]
    fn opening_keeps_the_installations() {
        for f in files() {
            let (p, _) = sumi_file::load(&f).unwrap();
            let before = p.models[0].entities.clone();
            let d = Doc::from_project(p);
            let mut bad = Vec::new();
            for (a, b) in d.entities().iter().zip(&before) {
                if !matches!(a.entity.as_str(), "ELECBOX" | "PLUMBFIX" | "DUCT" | "CONDUIT" | "AIRDUCT") {
                    continue;
                }
                let same_pts = a.pts.len() == b.pts.len() && a.pts.iter().zip(&b.pts).all(|(x, y)| (x - y).abs() < 1e-9);
                if !same_pts || a.element() != b.element() {
                    bad.push(format!("{} {}:\n  rust   {:?} {:?}\n  gambas {:?} {:?}", a.entity, a.id, a.element(), &a.pts, b.element(), &b.pts));
                }
            }
            assert!(bad.is_empty(), "{}: {} differ\n{}", f.display(), bad.len(), bad.iter().take(6).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    /// Moving a wall carries its boxes and fixtures along; moving a box along its wall keeps it on the wall.
    #[test]
    fn they_follow_their_wall() {
        let Some(f) = files().into_iter().next() else { return };
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = Doc::from_project(p);
        let Some((bi, host)) = d.entities().iter().enumerate().find_map(|(i, e)| match e.element() {
            Some(ElementData::ElecBox(b)) if b.side == "A" || b.side == "B" => Some((i, b.host)),
            _ => None,
        }) else {
            return;
        };
        let wi = d.entities().iter().position(|e| e.id == host).unwrap();
        let before = pts(&d.entities()[bi])[0];
        // the wall 0.25 m across its line
        let (_, u, _) = frame(&d.entities()[wi]).unwrap();
        let off = DVec3::new(-u.y, 0.0, u.x) * 0.25;
        let w = &mut d.entities_mut()[wi];
        for k in 0..w.pts.len() / 3 {
            w.pts[3 * k] += off.x;
            w.pts[3 * k + 2] += off.z;
        }
        d.rebuild_some(&[wi]);
        let after = pts(&d.entities()[bi])[0];
        assert!((after - before - off).length() < 1e-9, "{before:?} -> {after:?}, wall moved {off:?}");
        let Some(ElementData::ElecBox(b)) = d.entities()[bi].element() else { panic!() };
        assert_eq!(b.host, host);
        assert!(b.problem.is_empty() || b.problem.contains("fit"), "{}", b.problem);
        // its conduits end on it again
        let id = d.entities()[bi].id.clone();
        let r = Router::new(&d.project, d.entities());
        let anchor = r.anchor(&d.entities()[bi]);
        for e in d.entities() {
            let Some(ElementData::Conduit(c)) = e.element() else { continue };
            let q = pts(e);
            if c.from_id == id {
                assert!(q[0].distance(anchor) < 1e-9, "{} starts at {:?}, box at {anchor:?}", e.id, q[0]);
            }
            if c.to_id == id {
                assert!(q[q.len() - 1].distance(anchor) < 1e-9, "{} ends at {:?}, box at {anchor:?}", e.id, q[q.len() - 1]);
            }
        }
    }
}

#[cfg(test)]
mod timing {
    #[test]
    #[ignore]
    fn hotel_sync_time() {
        let f = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = crate::doc::Doc::from_project(p);
        for (name, f) in [("plumbing", super::sync_plumbing as fn(&mut crate::doc::Doc) -> Vec<usize>), ("electrical", super::sync_electrical)] {
            let t = std::time::Instant::now();
            let n = f(&mut d).len();
            println!("{name} {:?} ({n} changed)", t.elapsed());
        }
    }
}
