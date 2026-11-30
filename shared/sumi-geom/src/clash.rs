//! Missing voids (the user, 2026-11-28): where an installation crosses concrete and the model has no void for it.
//! In a survey of an existing building the hole is there in reality but missing in the model; in a building modeled
//! from plans it has to be designed. Each crossing becomes an issue (BCF) pinned there.
//!
//! The concrete's meshes already have the voids the model cuts (slab holes for shafts, stairs and lifts, wall and
//! shear wall openings), so a run that goes through a void meets none of its faces: a crossing is a run meeting the
//! faces of a concrete element. Electrical conduits are embedded in slabs and walls when they are poured, so they
//! count only against columns.

use std::collections::HashMap;

use glam::DVec3;
use sumi_file::data::ElementData;
use sumi_file::Entity;

use crate::{Ctx, Item};

/// Room left around what passes (each side, m): typical values, for the user to check.
pub const CLEARANCE_PIPE: f64 = 0.025;
pub const CLEARANCE_LINE: f64 = 0.025;
pub const CLEARANCE_AIR: f64 = 0.05;
pub const CLEARANCE_CONDUIT: f64 = 0.02;
/// Hits on one element farther apart than this along a run are separate penetrations (m)
const PENETRATION_GAP: f64 = 0.8;

/// What crosses: an installation run.
#[derive(Debug, Clone)]
pub struct Run {
    pub entity: usize,
    pub id: String,
    /// pipe, conduit, line (HVAC), air duct, shaft
    pub kind: &'static str,
    /// Its system (cold, drain, power, refrigerant, supply... a shaft's use)
    pub system: String,
    /// Its axis
    pub path: Vec<DVec3>,
    /// Across: width and height of what has to pass (m, without the clearance)
    pub size: (f64, f64),
    pub clearance: f64,
    /// Only against columns (an electrical conduit, embedded elsewhere)
    pub columns_only: bool,
    /// A shaft's rotation (degrees, as fixtures': its width along (cos, -sin))
    pub rotation: f64,
}

/// A crossing without a void.
#[derive(Debug, Clone)]
pub struct Crossing {
    /// The run's entity and the concrete's
    pub run: usize,
    pub concrete: usize,
    pub run_id: String,
    pub concrete_id: String,
    pub run_kind: &'static str,
    pub system: String,
    /// SLAB, BEAM, COLUMN, SHEARWALL, FOOTING, STRIPFOOTING, STAIR
    pub concrete_gender: String,
    /// The middle of where it goes through
    pub at: DVec3,
    /// The run's direction there
    pub dir: DVec3,
    /// The void it needs (width, height across the run, m), clearance included
    pub void: (f64, f64),
    /// How much of the run is inside the concrete (m)
    pub length: f64,
}

/// The installation runs of a model.
pub fn runs(ents: &[Entity]) -> Vec<Run> {
    let mut out = Vec::new();
    for (k, e) in ents.iter().enumerate() {
        let path: Vec<DVec3> = e.points().map(DVec3::from).collect();
        if path.len() < 2 {
            continue;
        }
        let run = |kind, system: &str, size, clearance, columns_only| Run {
            entity: k,
            id: e.id.clone(),
            kind,
            system: system.to_string(),
            path: path.clone(),
            size,
            clearance,
            columns_only,
            rotation: 0.0,
        };
        let mm = |d: f64, dflt: f64| (if d > 0.0 { d } else { dflt }) / 1000.0;
        match e.element() {
            Some(ElementData::Pipe(d)) => {
                let dia = mm(d.diameter, 20.0);
                out.push(run("pipe", &d.system, (dia, dia), CLEARANCE_PIPE, false));
            }
            Some(ElementData::Conduit(d)) => {
                let dia = mm(d.diameter, 20.0);
                let hvac = matches!(d.system.as_str(), "refrigerant" | "condensate" | "heating");
                if hvac {
                    out.push(run("line", &d.system, (dia, dia), CLEARANCE_LINE, false));
                } else {
                    out.push(run("conduit", &d.system, (dia, dia), CLEARANCE_CONDUIT, true));
                }
            }
            Some(ElementData::AirDuct(d)) => {
                let w = if d.width > 0.0 { d.width } else { 0.3 };
                let h = if d.shape == "round" { w } else if d.height > 0.0 { d.height } else { 0.2 };
                out.push(run("air duct", &d.system, (w, h), CLEARANCE_AIR, false));
            }
            Some(ElementData::Duct(d)) => {
                // a shaft: its box from its bottom to its top
                out.push(Run { rotation: d.rotation, ..run("shaft", &d.usage, (d.width, d.depth), 0.0, false) });
            }
            _ => {}
        }
    }
    out
}

/// Concrete elements: what they are, by entity.
fn concrete(ctx: &Ctx, e: &Entity) -> bool {
    let is_concrete = |m: &str| ctx.materials.get(m).is_none_or(|m| m.category.eq_ignore_ascii_case("concrete"));
    match e.element() {
        Some(ElementData::Member(d)) => ctx.sections.get(d.section.as_str()).is_none_or(|s| is_concrete(&s.material)),
        Some(ElementData::Slab(d)) => is_concrete(&d.material),
        Some(ElementData::ShearWall(d)) => is_concrete(&d.material),
        Some(ElementData::Footing(d)) => is_concrete(&d.material),
        Some(ElementData::StripFooting(d)) => is_concrete(&d.material),
        Some(ElementData::Stair(_)) => true,
        _ => false,
    }
}

/// Lines that stand for a run's section along a segment: its axis, and for big ones (air ducts, shafts) its four
/// edges, so a void smaller than the duct still shows.
fn lines(r: &Run, a: DVec3, b: DVec3) -> Vec<(DVec3, DVec3)> {
    let mut v = vec![(a, b)];
    let (w, h) = r.size;
    if w.max(h) < 0.05 {
        return v;
    }
    let d = (b - a).normalize_or(DVec3::Y);
    // across: horizontal and the other one
    let side = if d.y.abs() > 0.9 { DVec3::X } else { d.cross(DVec3::Y).normalize() };
    let up = side.cross(d).normalize();
    let (side, up) = if r.kind == "shaft" {
        // a shaft's sides are along its rotation (fixtures' heading)
        let (s, c) = r.rotation.to_radians().sin_cos();
        (DVec3::new(c, 0.0, -s), DVec3::new(s, 0.0, c))
    } else {
        (side, up)
    };
    // a hair inside the edges, so a void exactly its size lets it through
    let (hw, hh) = (w / 2.0 - 0.005, h / 2.0 - 0.005);
    for (x, y) in [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)] {
        let o = side * x + up * y;
        v.push((a + o, b + o));
    }
    v
}

/// Where a segment meets triangles: the parameters (0..1) along it.
fn hits(a: DVec3, b: DVec3, tris: &[crate::builder::Vertex]) -> Vec<f64> {
    let d = b - a;
    let mut out = Vec::new();
    for t in tris.chunks_exact(3) {
        let (p, q, r) = (crate::builder::to_d(t[0].pos), crate::builder::to_d(t[1].pos), crate::builder::to_d(t[2].pos));
        if let Some(s) = crate::ray_triangle(a, d, p, q, r) {
            if s > 1e-6 && s < 1.0 - 1e-6 {
                out.push(s);
            }
        }
    }
    out
}

/// Every crossing of an installation through concrete without a void (`items` by entity: `by_entity`).
pub fn check(ctx: &Ctx, ents: &[Entity], items: &[Item], by_entity: &[Option<usize>]) -> Vec<Crossing> {
    let concrete_items: Vec<&Item> = items.iter().filter(|i| !i.geo.tris.is_empty() && concrete(ctx, &ents[i.entity])).collect();
    // a grid of 4 m cells in plan over the concrete, for big models
    const CELL: f64 = 4.0;
    let cell = |x: f64| (x / CELL).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, it) in concrete_items.iter().enumerate() {
        for i in cell(it.lo.x)..=cell(it.hi.x) {
            for j in cell(it.lo.z)..=cell(it.hi.z) {
                grid.entry((i, j)).or_default().push(k);
            }
        }
    }
    let mut out: Vec<Crossing> = Vec::new();
    for r in runs(ents) {
        if by_entity.get(r.entity).copied().flatten().is_none() {
            continue;
        }
        // per concrete element: where along the run (m from its start) it meets its faces
        let mut found: HashMap<usize, Vec<f64>> = HashMap::new();
        let reach = r.size.0.max(r.size.1) / 2.0 + 0.01;
        let mut along = 0.0;
        for seg in r.path.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let l = a.distance(b);
            if l < 1e-6 {
                continue;
            }
            let (lo, hi) = (a.min(b) - DVec3::splat(reach), a.max(b) + DVec3::splat(reach));
            let mut cands: Vec<usize> = Vec::new();
            for i in cell(lo.x)..=cell(hi.x) {
                for j in cell(lo.z)..=cell(hi.z) {
                    if let Some(v) = grid.get(&(i, j)) {
                        cands.extend(v);
                    }
                }
            }
            cands.sort_unstable();
            cands.dedup();
            for k in cands {
                let it = concrete_items[k];
                if it.entity == r.entity || it.hi.cmplt(lo).any() || it.lo.cmpgt(hi).any() {
                    continue;
                }
                if r.columns_only && it.gender != "COLUMN" {
                    continue;
                }
                let mut ts: Vec<f64> = Vec::new();
                for (p, q) in lines(&r, a, b) {
                    ts.extend(hits(p, q, &it.geo.tris));
                }
                if !ts.is_empty() {
                    found.entry(k).or_default().extend(ts.iter().map(|t| along + t * l));
                }
            }
            along += l;
        }
        // a point at s m along the run, and its direction there
        let at = |s: f64| -> (DVec3, DVec3) {
            let mut left = s;
            for seg in r.path.windows(2) {
                let l = seg[0].distance(seg[1]);
                if l < 1e-6 {
                    continue;
                }
                if left <= l {
                    return (seg[0].lerp(seg[1], left / l), (seg[1] - seg[0]) / l);
                }
                left -= l;
            }
            let n = r.path.len();
            (r.path[n - 1], (r.path[n - 1] - r.path[n - 2]).normalize_or(DVec3::Y))
        };
        for (k, mut ss) in found {
            let it = concrete_items[k];
            ss.sort_by(f64::total_cmp);
            ss.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
            // hits close together along the run are one penetration (its faces in and out, an edge it runs along);
            // farther apart, another one (a pipe going down through a slab and up again elsewhere)
            let mut pens: Vec<(f64, f64)> = Vec::new();
            for &x in &ss {
                match pens.last_mut() {
                    Some(p) if x - p.1 <= PENETRATION_GAP => p.1 = x,
                    _ => pens.push((x, x)),
                }
            }
            let c = 2.0 * r.clearance;
            for (s0, s1) in pens {
                let (p, dir) = at((s0 + s1) / 2.0);
                out.push(Crossing {
                    run: r.entity,
                    concrete: it.entity,
                    run_id: r.id.clone(),
                    concrete_id: it.id.clone(),
                    run_kind: r.kind,
                    system: r.system.clone(),
                    concrete_gender: it.gender.clone(),
                    at: p,
                    dir,
                    void: (r.size.0 + c, r.size.1 + c),
                    length: s1 - s0,
                });
            }
        }
    }
    out.sort_by(|a, b| (&a.concrete_id, &a.run_id).cmp(&(&b.concrete_id, &b.run_id)));
    out
}
