//! The structure's own elements follow their levels (`ShearWalls.Sync`, `Stairs.Sync`, `Lifts.Sync`), outside the
//! Undo:
//! - a shear wall spans its storey (from its level's base less `below` to the level plus `above`) and says its
//!   problem; a strip footing follows its shear wall;
//! - a stair stands on its bottom level and climbs to its top (the next one by default), counts its risers, riser,
//!   tread and Blondel, and checks the rules (typical values) with the headroom under the beams over it;
//! - a lift stops at every level from its bottom to its top and builds its concrete core: four shear walls a storey
//!   around the shaft (ids `<lift>:front<k>`...) with a door at each stop, and strip footings under the pit.

use glam::{DVec2, DVec3};
use sumi_file::data::{ElementData, LiftData, ShearWallData, StairData, StripFootingData};
use sumi_file::{Entity, Project};

use crate::doc::Doc;

const MAX_RISER: f64 = 0.18;
const MIN_TREAD: f64 = 0.26;
const BLONDEL_MIN: f64 = 0.60;
const BLONDEL_MAX: f64 = 0.66;
const MIN_WIDTH: f64 = 1.0;
const MAX_FLIGHT: usize = 18;
const MIN_HEADROOM: f64 = 2.0;
const SIDE_CLEAR: f64 = 0.4;
const BACK_CLEAR: f64 = 0.3;
const MIN_CAR: (f64, f64) = (1.1, 1.4);
const MIN_PIT: f64 = 1.1;
const MIN_OVERHEAD: f64 = 3.4;
const MIN_DOOR: (f64, f64) = (0.8, 2.0);

fn pts(e: &Entity) -> Vec<DVec3> {
    e.points().map(DVec3::from).collect()
}

/// The levels sorted by elevation: (name, elevation, height)
fn levels(p: &Project) -> Vec<(String, f64, f64)> {
    let mut l: Vec<(String, f64, f64)> = p.levels.iter().map(|l| (l.name.clone(), l.elevation, l.height)).collect();
    l.sort_by(|a, b| a.1.total_cmp(&b.1));
    l
}

/// Where a level's storey starts (`Floors.LevelBase`): the level below, or the lowest's foundation depth
fn level_base(lv: &[(String, f64, f64)], k: usize) -> f64 {
    if k > 0 { lv[k - 1].1 } else { lv[0].1 - lv[0].2 }
}

fn set_pts(e: &mut Entity, p: &[DVec3]) {
    e.pts = p.iter().flat_map(|v| [v.x, v.y, v.z]).collect();
}

fn inside(f: &[DVec2], x: f64, z: f64) -> bool {
    let mut b = false;
    let mut j = f.len() - 1;
    for i in 0..f.len() {
        if (f[i].y > z) != (f[j].y > z) && x < (f[j].x - f[i].x) * (z - f[i].y) / (f[j].y - f[i].y) + f[i].x {
            b = !b;
        }
        j = i;
    }
    b
}

fn on_edge(f: &[DVec2], x: f64, z: f64) -> bool {
    let p = DVec2::new(x, z);
    (0..f.len()).any(|k| {
        let (a, b) = (f[k], f[(k + 1) % f.len()]);
        let d = b - a;
        let l2 = d.length_squared();
        l2 > 0.0 && (a + d * ((p - a).dot(d) / l2).clamp(0.0, 1.0)).distance(p) <= 0.001
    })
}

/// How many points of f fall in the slab's quad, edges included (`CornersIn`)
fn corners_in(s: &Entity, f: &[DVec2]) -> usize {
    let q: Vec<DVec2> = pts(s).iter().take(4).map(|p| DVec2::new(p.x, p.z)).collect();
    f.iter().filter(|p| inside(&q, p.x, p.y) || on_edge(&q, p.x, p.y)).count()
}

fn is_level(s: &Entity) -> bool {
    let q = pts(s);
    q.len() >= 4 && q.iter().all(|p| (p.y - q[0].y).abs() <= 0.001)
}

/// Runs the syncs; the indices of what changed (the lift cores' walls and footings may be added or removed: then
/// the caller rebuilds everything)
pub fn sync(d: &mut Doc) -> (Vec<usize>, bool) {
    let mut out = Vec::new();
    let structural = sync_lifts(d);
    out.extend(sync_shear_walls(d));
    out.extend(sync_stairs(d));
    out.sort_unstable();
    out.dedup();
    (out, structural)
}

// ---------------------------------------------------------------- shear walls and strip footings

/// A shear wall's level (`ShearWalls.LevelOf`): its own, else the one at its base, else the first above it
fn wall_level(lv: &[(String, f64, f64)], d: &ShearWallData, y: f64) -> Option<usize> {
    lv.iter()
        .position(|l| !d.level.is_empty() && l.0 == d.level)
        .or_else(|| lv.iter().position(|l| (l.1 - y).abs() < 0.01))
        .or_else(|| lv.iter().position(|l| l.1 > y - 0.01))
}

/// Fits a shear wall to its storey (`ShearWalls.Update`); true if it changed
fn update_shear_wall(lv: &[(String, f64, f64)], e: &mut Entity) -> bool {
    let Some(ElementData::ShearWall(mut w)) = e.element() else { return false };
    let mut q = pts(e);
    if q.len() < 2 {
        return false;
    }
    let old = (q.clone(), w.clone());
    if q.len() < 4 {
        q.truncate(2);
        q.push(q[1]);
        q.push(q[0]);
    }
    let (y0, y1) = match wall_level(lv, &w, q[0].y) {
        Some(k) => {
            if w.level.is_empty() {
                w.level = lv[k].0.clone();
            }
            (level_base(lv, k) - w.below, lv[k].1 + w.above)
        }
        None => (q[0].y, q[2].y),
    };
    q = vec![DVec3::new(q[0].x, y0, q[0].z), DVec3::new(q[1].x, y0, q[1].z), DVec3::new(q[1].x, y1, q[1].z), DVec3::new(q[0].x, y1, q[0].z)];
    w.height = y1 - y0;
    let l = DVec2::new(q[1].x - q[0].x, q[1].z - q[0].z).length();
    w.length = l;
    // its problem: no length, no height, openings outside it or overlapping
    let base = wall_level(lv, &w, y0 + w.below).map(|k| level_base(lv, k)).unwrap_or(y0 + w.below);
    let holes: Vec<[f64; 4]> = w
        .openings
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "none")
        .filter_map(|s| {
            let v: Vec<f64> = s.split(';').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
            (v.len() >= 4).then(|| [v[0], base + v[1], v[0] + v[2], base + v[1] + v[3]])
        })
        .collect();
    w.problem = if l <= 0.0 {
        "it has no length".into()
    } else if y1 - y0 <= 0.0 {
        "it has no height: no level to reach".into()
    } else {
        let mut why = String::new();
        'h: for i in 0..holes.len() {
            let a = holes[i];
            if a[0] < -1e-6 || a[2] > l + 1e-6 || a[1] < y0 - 1e-6 || a[3] > y1 + 1e-6 || a[2] <= a[0] || a[3] <= a[1] {
                why = format!("opening {} is outside the wall", i + 1);
                break;
            }
            for j in 0..i {
                let b = holes[j];
                if a[0] < b[2] - 1e-6 && b[0] < a[2] - 1e-6 && a[1] < b[3] - 1e-6 && b[1] < a[3] - 1e-6 {
                    why = format!("openings {} and {} overlap", j + 1, i + 1);
                    break 'h;
                }
            }
        }
        why
    };
    let changed = old.0.len() != q.len() || old.0.iter().zip(&q).any(|(a, b)| a.distance(*b) > 1e-9) || old.1 != w;
    if changed {
        set_pts(e, &q);
        e.set_element(&ElementData::ShearWall(w));
    }
    changed
}

/// A strip footing under its shear wall, its ends `ext` beyond (`ShearWalls.FollowWall`); true if it changed
fn follow_wall(ents: &[Entity], e: &mut Entity) -> bool {
    let Some(ElementData::StripFooting(mut f)) = e.element() else { return false };
    let old = (e.pts.clone(), f.clone());
    let mut q = pts(e);
    q.resize(2, DVec3::ZERO);
    match ents.iter().find(|w| w.id == f.wall && w.entity == "SHEARWALL") {
        None => f.problem = "its shear wall is gone".into(),
        Some(w) => {
            f.problem = String::new();
            let wp = pts(w);
            let l = DVec2::new(wp[1].x - wp[0].x, wp[1].z - wp[0].z).length();
            if l > 0.0 {
                let (ux, uz) = ((wp[1].x - wp[0].x) / l, (wp[1].z - wp[0].z) / l);
                q[0] = DVec3::new(wp[0].x - ux * f.ext, wp[0].y, wp[0].z - uz * f.ext);
                q[1] = DVec3::new(wp[1].x + ux * f.ext, wp[0].y, wp[1].z + uz * f.ext);
                f.length = l + 2.0 * f.ext;
            }
        }
    }
    set_pts(e, &q);
    e.set_element(&ElementData::StripFooting(f.clone()));
    let changed = e.pts.len() != old.0.len() || e.pts.iter().zip(&old.0).any(|(a, b)| (a - b).abs() > 1e-9) || old.1 != f;
    if !changed {
        e.pts = old.0;
    }
    changed
}

fn sync_shear_walls(d: &mut Doc) -> Vec<usize> {
    let lv = levels(&d.project);
    let mut out = Vec::new();
    for i in 0..d.entities().len() {
        let e = &d.entities()[i];
        if e.entity != "SHEARWALL" || e.id.contains('~') {
            continue;
        }
        let mut x = e.clone();
        if update_shear_wall(&lv, &mut x) {
            d.entities_mut()[i] = x;
            out.push(i);
        }
    }
    for i in 0..d.entities().len() {
        if d.entities()[i].entity != "STRIPFOOTING" {
            continue;
        }
        let mut x = d.entities()[i].clone();
        if follow_wall(d.entities(), &mut x) {
            d.entities_mut()[i] = x;
            out.push(i);
        }
    }
    out
}

// ---------------------------------------------------------------- stairs

fn shape(d: &StairData) -> &str {
    match d.shape.as_str() {
        "l" | "L" => "L",
        "u" | "U" => "U",
        "spiral" => "spiral",
        _ => "straight",
    }
}

fn two_flights(d: &StairData) -> bool {
    matches!(shape(d), "L" | "U") || (shape(d) == "straight" && d.split > 0)
}

/// The height of the walking surface at x, z (`Stairs.SurfaceAt`)
fn surface_at(p0: DVec3, d: &StairData, x: f64, z: f64) -> Option<f64> {
    let n = sumi_geom::holes::stair_count(d).max(1);
    let r = d.height / n as f64;
    let t = sumi_geom::holes::stair_tread(d, n);
    let mut v = None;
    for pc in sumi_geom::stairs::pieces(p0, d) {
        match pc {
            sumi_geom::stairs::Piece::Flight { o, dir, y, n, .. } => {
                let run = (n as f64 - 1.0) * t;
                let rr = DVec2::new(-dir.y, dir.x);
                let w = d.width;
                let q = [o + rr * (-w / 2.0), o + rr * (w / 2.0), o + rr * (w / 2.0) + dir * run, o + rr * (-w / 2.0) + dir * run];
                if !inside(&q, x, z) {
                    continue;
                }
                let s = (DVec2::new(x, z) - o).dot(dir);
                let k = (((s / t).floor() as i64 + 1).max(1)).min(n as i64 - 1);
                v = Some(y + k as f64 * r);
            }
            sumi_geom::stairs::Piece::Landing { quad, y, .. } => {
                if inside(&quad, x, z) {
                    v = Some(y);
                }
            }
            sumi_geom::stairs::Piece::Wedge { poly, y } => {
                if inside(&poly, x, z) {
                    v = Some(y);
                }
            }
        }
    }
    v
}

/// Fits a stair to its levels and checks its rules (`Stairs.Update`); true if it changed
fn update_stair(p: &Project, ents: &[Entity], e: &mut Entity) -> bool {
    let Some(ElementData::Stair(mut s)) = e.element() else { return false };
    let mut q = pts(e);
    if q.is_empty() {
        return false;
    }
    let old = (q[0], s.clone());
    let lv = levels(p);
    let bottom = lv.iter().position(|l| !s.bottom.is_empty() && l.0 == s.bottom).or_else(|| lv.iter().rposition(|l| l.1 <= q[0].y + 0.01));
    let top = lv.iter().position(|l| !s.top.is_empty() && l.0 == s.top).or_else(|| match bottom {
        Some(b) => lv.iter().position(|l| l.1 > lv[b].1 + 0.01),
        None => lv.iter().position(|l| l.1 > q[0].y + 0.01),
    });
    if let Some(b) = bottom {
        q[0].y = lv[b].1;
    }
    // the level above it, when it gets there
    let reach = top.map(|t| lv[t].1 - q[0].y);
    if let Some(h) = reach {
        s.height = h;
    }
    // Derive. A riser of its own sets its height: as many risers as fit up to the level (or its own number of
    // them), which may stop short of the level (a mezzanine, a landing, a raised floor)
    let mut n = sumi_geom::holes::stair_count(&s);
    if s.riser_set > 0.0 && (s.height > 0.0 || s.risers > 0) {
        s.height = n as f64 * s.riser_set;
        n = sumi_geom::holes::stair_count(&s);
    }
    let r = if n > 0 { s.height / n as f64 } else { 0.0 };
    s.count = n as i64;
    s.riser = r;
    s.tread = sumi_geom::holes::stair_tread(&s, n);
    s.blondel = 2.0 * r + s.tread;
    s.sweep = if shape(&s) == "spiral" && s.radius + s.width / 2.0 > 0.0 { ((n as f64 - 1.0) * s.tread / (s.radius + s.width / 2.0)).to_degrees() } else { 0.0 };
    // the rules
    let mut a: Vec<String> = Vec::new();
    if s.height <= 0.0 {
        a.push("it has no level above to climb to".into());
    } else {
        let n1 = if two_flights(&s) { (n / 2).max(1) } else { n };
        let n2 = n - n1;
        let w = s.width;
        if r > MAX_RISER + 1e-6 {
            a.push(format!("risers of {r:.3} m, over {MAX_RISER}"));
        }
        if s.tread < MIN_TREAD - 1e-6 {
            a.push(format!("treads of {:.3} m, under {MIN_TREAD}", s.tread));
        }
        // with its own riser or tread, Blondel's rule is no longer kept by construction
        if (s.riser_set > 0.0 || s.tread_set > 0.0) && !(BLONDEL_MIN - 1e-6..=BLONDEL_MAX + 1e-6).contains(&s.blondel) {
            a.push(format!("2 risers + tread = {:.3} m, outside {BLONDEL_MIN} to {BLONDEL_MAX}", s.blondel));
        }
        if let Some(h) = reach.filter(|&h| s.height > h + 0.005) {
            a.push(format!("it climbs {:.3} m, past the level above ({h:.3} m)", s.height));
        }
        if two_flights(&s) && n1 != n2 {
            a.push(format!("flights of {n1} and {n2} risers: they must be equal (an even number of risers)"));
        }
        if w < MIN_WIDTH - 1e-6 {
            a.push(format!("{w:.2} m wide, under {MIN_WIDTH}"));
        }
        if shape(&s) != "spiral" && (n1 > MAX_FLIGHT || n2 > MAX_FLIGHT) {
            a.push(format!("a flight of {} risers, over {MAX_FLIGHT}: it needs a landing", n1.max(n2)));
        }
        let landing = if shape(&s) == "L" || s.landing <= 0.0 { s.width } else { s.landing };
        if shape(&s) == "U" && landing < w - 1e-6 {
            a.push(format!("a landing of {landing:.2} m, shorter than the width"));
        }
        // the headroom under the beams over it
        let foot = sumi_geom::holes::stair_footprint(q[0], &s);
        let ftop = q[0].y + s.height;
        let mut least: Option<(f64, String)> = None;
        for o in ents {
            let Some(ElementData::Member(m)) = o.element().filter(|_| o.entity == "BEAM") else { continue };
            let b = pts(o);
            if b.len() < 2 || b[0].y < q[0].y + 0.5 || b[0].y.max(b[1].y) > ftop + 0.01 {
                continue;
            }
            let bottom = b[0].y.min(b[1].y) - p.sections.iter().find(|x| x.name == m.section).map(|x| x.h).unwrap_or(0.0);
            let l = DVec2::new(b[1].x - b[0].x, b[1].z - b[0].z).length();
            let steps = ((l / 0.05).ceil() as usize).max(1);
            for i in 0..=steps {
                let (x, z) = (b[0].x + (b[1].x - b[0].x) * i as f64 / steps as f64, b[0].z + (b[1].z - b[0].z) * i as f64 / steps as f64);
                if !foot.iter().any(|f| inside(f, x, z)) {
                    continue;
                }
                let Some(v) = surface_at(q[0], &s, x, z) else { continue };
                if least.as_ref().is_none_or(|l| bottom - v < l.0) {
                    least = Some((bottom - v, o.id.clone()));
                }
            }
        }
        match &least {
            Some((c, who)) => {
                s.headroom = *c;
                if *c < MIN_HEADROOM - 1e-6 {
                    a.push(format!("{c:.2} m of headroom under {who}, under {MIN_HEADROOM}"));
                }
            }
            None => s.headroom = 0.0,
        }
        // its opening across a slab's edge
        let out: Vec<DVec2> = sumi_geom::holes::stair_footprint(q[0], &s).into_iter().flatten().collect();
        let outline = sumi_geom::holes::stair_outline_pub(q[0], &s);
        let f = if outline.is_empty() { out } else { outline };
        for o in ents.iter().filter(|o| o.entity == "SLAB") {
            if o.points().count() < 4 || !is_level(o) || (pts(o)[0].y - ftop).abs() > 0.01 {
                continue;
            }
            let k = corners_in(o, &f);
            if k > 0 && k < f.len() {
                a.push(format!("its opening crosses the edge of slab {}", o.id));
                break;
            }
        }
    }
    s.problem = a.join("; ");
    let changed = old.0.distance(q[0]) > 1e-9 || old.1 != s;
    if changed {
        set_pts(e, &q);
        e.set_element(&ElementData::Stair(s));
    }
    changed
}

fn sync_stairs(d: &mut Doc) -> Vec<usize> {
    let mut out = Vec::new();
    for i in 0..d.entities().len() {
        if d.entities()[i].entity != "STAIR" || d.entities()[i].id.contains('~') {
            continue;
        }
        let mut x = d.entities()[i].clone();
        if update_stair(&d.project, d.entities(), &mut x) {
            d.entities_mut()[i] = x;
            out.push(i);
        }
    }
    out
}

// ---------------------------------------------------------------- lifts

/// Where its door faces (u) and its right (r), in plan (`Lifts.Axes`)
fn axes(l: &LiftData) -> (DVec2, DVec2) {
    let (s, c) = l.rotation.to_radians().sin_cos();
    (DVec2::new(s, c), DVec2::new(-c, s))
}

/// The axis line of each core wall, corner to corner (`Lifts.WallLine`)
fn wall_line(p: DVec3, l: &LiftData, side: &str) -> (DVec2, DVec2) {
    let (u, r) = axes(l);
    let (w, dp) = (l.width / 2.0 + l.wall / 2.0, l.depth / 2.0 + l.wall / 2.0);
    let c = DVec2::new(p.x, p.z);
    match side {
        "front" => (c + u * dp - r * w, c + u * dp + r * w),
        "back" => (c - u * dp - r * w, c - u * dp + r * w),
        "left" => (c - r * w - u * dp, c - r * w + u * dp),
        _ => (c + r * w - u * dp, c + r * w + u * dp),
    }
}

/// Gambas' `CStr(Round(x, -6))`
fn r6(x: f64) -> String {
    format!("{}", (x * 1e6).round() / 1e6 + 0.0)
}

/// The front door, centred, with its sill from the storey's base (`Lifts.Door`)
fn door(l: &LiftData, sill: f64) -> String {
    let len = l.width + l.wall;
    format!("{};{};{};{}", r6(len / 2.0 - l.door_width / 2.0), r6(sill), l.door_width, l.door_height)
}

/// Builds, moves or removes the lifts' cores (`Lifts.Sync`); true if any entity was added or removed or changed
fn sync_lifts(d: &mut Doc) -> bool {
    let lifts: Vec<usize> = d.entities().iter().enumerate().filter(|(_, e)| e.entity == "LIFT" && !e.id.contains('~')).map(|(i, _)| i).collect();
    let owned = d.entities().iter().any(|e| match e.element() {
        Some(ElementData::ShearWall(w)) => !w.lift.is_empty(),
        Some(ElementData::StripFooting(f)) => !f.lift.is_empty(),
        _ => false,
    });
    if lifts.is_empty() && !owned {
        return false;
    }
    let lv = levels(&d.project);
    let mut changed = false;
    let mut wanted: std::collections::HashSet<String> = Default::default();
    for &i in &lifts {
        let mut e = d.entities()[i].clone();
        let Some(ElementData::Lift(mut l)) = e.element() else { continue };
        let old = (e.pts.clone(), l.clone());
        let mut q = pts(&e);
        if q.is_empty() {
            continue;
        }
        if q.len() < 2 {
            q.push(q[0]);
        }
        let (Some(b), Some(t)) = (lv.iter().position(|x| x.0 == l.bottom), lv.iter().position(|x| x.0 == l.top)) else { continue };
        let stops: Vec<usize> = (0..lv.len()).filter(|&k| lv[k].1 >= lv[b].1 - 0.001 && lv[k].1 <= lv[t].1 + 0.001).collect();
        if let (Some(&s0), Some(&s1)) = (stops.first(), stops.last()) {
            q[0].y = lv[s0].1;
            q[1] = DVec3::new(q[0].x, lv[s1].1 + l.overhead, q[0].z);
        }
        l.stops = stops.len() as i64;
        // its walls and footings
        if stops.len() >= 2 {
            for (k, &s) in stops.iter().enumerate() {
                let base = level_base(&lv, s);
                let below = if k == 0 { base - (lv[s].1 - l.pit) } else { 0.0 };
                let above = if k == stops.len() - 1 { l.overhead } else { 0.0 };
                for side in ["front", "back", "left", "right"] {
                    let mut open = "none".to_string();
                    if side == "front" {
                        if k > 0 {
                            open = door(&l, 0.0);
                        }
                        if k == stops.len() - 1 {
                            let dd = door(&l, lv[s].1 - base);
                            open = if open == "none" { dd } else { format!("{open}|{dd}") };
                        }
                    }
                    let id = format!("{}:{side}{k}", e.id);
                    wanted.insert(id.clone());
                    let (a, bb) = wall_line(q[0], &l, side);
                    let mut w = match d.entities().iter().position(|x| x.id == id) {
                        Some(j) => d.entities()[j].clone(),
                        None => {
                            let mut x = crate::tools::base_entity("SHEARWALL", "Structure/Lifts", id.clone(), &[]);
                            x.set_element(&ElementData::new("SHEARWALL").unwrap());
                            x
                        }
                    };
                    let mut wd = match w.element() {
                        Some(ElementData::ShearWall(x)) => x,
                        _ => ShearWallData::default(),
                    };
                    let mut wp = pts(&w);
                    wp.resize(4, DVec3::ZERO);
                    wp[0] = DVec3::new(a.x, wp[0].y, a.y);
                    wp[1] = DVec3::new(bb.x, wp[1].y, bb.y);
                    wd.lift = e.id.clone();
                    wd.level = lv[s].0.clone();
                    wd.openings = open;
                    wd.material = l.material.clone();
                    wd.thickness = l.wall;
                    wd.below = below;
                    wd.above = above;
                    set_pts(&mut w, &wp);
                    w.set_element(&ElementData::ShearWall(wd));
                    update_shear_wall(&lv, &mut w);
                    match d.entities().iter().position(|x| x.id == id) {
                        Some(j) => {
                            if d.entities()[j].pts != w.pts || d.entities()[j].data != w.data {
                                d.entities_mut()[j] = w;
                                changed = true;
                            }
                        }
                        None => {
                            d.entities_mut().push(w);
                            changed = true;
                        }
                    }
                    if k == 0 {
                        let fid = format!("{}:foot-{side}", e.id);
                        wanted.insert(fid.clone());
                        let mut f = match d.entities().iter().position(|x| x.id == fid) {
                            Some(j) => d.entities()[j].clone(),
                            None => {
                                let mut x = crate::tools::base_entity("STRIPFOOTING", "Structure/Footings", fid.clone(), &[]);
                                x.set_element(&ElementData::new("STRIPFOOTING").unwrap());
                                x
                            }
                        };
                        let mut fd = match f.element() {
                            Some(ElementData::StripFooting(x)) => x,
                            _ => StripFootingData::default(),
                        };
                        fd.lift = e.id.clone();
                        fd.wall = id.clone();
                        fd.material = l.material.clone();
                        fd.b = l.foot_b;
                        fd.h = l.foot_h;
                        fd.k = l.k;
                        fd.ext = l.wall / 2.0;
                        f.set_element(&ElementData::StripFooting(fd));
                        follow_wall(d.entities(), &mut f);
                        match d.entities().iter().position(|x| x.id == fid) {
                            Some(j) => {
                                if d.entities()[j].pts != f.pts || d.entities()[j].data != f.data {
                                    d.entities_mut()[j] = f;
                                    changed = true;
                                }
                            }
                            None => {
                                d.entities_mut().push(f);
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        // its rules
        let mut a: Vec<String> = Vec::new();
        if stops.len() < 2 {
            a.push("it needs two stops at least: give bottom and top levels".into());
        } else {
            if l.width < l.car_width + SIDE_CLEAR - 1e-6 {
                a.push(format!("the shaft is {:.2} m wide: the car needs {:.2}", l.width, l.car_width + SIDE_CLEAR));
            }
            if l.depth < l.car_depth + BACK_CLEAR - 1e-6 {
                a.push(format!("the shaft is {:.2} m deep: the car needs {:.2}", l.depth, l.car_depth + BACK_CLEAR));
            }
            if l.car_width < MIN_CAR.0 - 1e-6 || l.car_depth < MIN_CAR.1 - 1e-6 {
                a.push(format!("a car of {} x {}, under the accessible {} x {}", l.car_width, l.car_depth, MIN_CAR.0, MIN_CAR.1));
            }
            if l.door_width > l.car_width + 1e-6 {
                a.push("the door is wider than the car".into());
            }
            if l.door_width < MIN_DOOR.0 - 1e-6 {
                a.push(format!("a door of {} m, under {}", l.door_width, MIN_DOOR.0));
            }
            if l.door_height < MIN_DOOR.1 - 1e-6 {
                a.push(format!("a door {} m high, under {}", l.door_height, MIN_DOOR.1));
            }
            if l.pit < MIN_PIT - 1e-6 {
                a.push(format!("a pit of {} m, under {MIN_PIT}", l.pit));
            }
            if l.overhead < MIN_OVERHEAD - 1e-6 {
                a.push(format!("an overhead of {} m, under {MIN_OVERHEAD}", l.overhead));
            }
            let shaft: Vec<DVec2> = sumi_geom::holes::lift_shaft(q[0], &l, 0.0);
            for &s in &stops {
                if let Some(o) = d.entities().iter().filter(|o| o.entity == "SLAB" && o.points().count() >= 4 && is_level(o) && (pts(o)[0].y - lv[s].1).abs() <= 0.01).find(|o| {
                    let k = corners_in(o, &shaft);
                    k > 0 && k < 4
                }) {
                    a.push(format!("the shaft crosses the edge of slab {}", o.id));
                }
            }
        }
        l.problem = a.join("; ");
        set_pts(&mut e, &q);
        e.set_element(&ElementData::Lift(l.clone()));
        if old.0 != e.pts || old.1 != l {
            d.entities_mut()[i] = e;
            changed = true;
        }
    }
    // what no lift wants any more
    let before = d.entities().len();
    d.entities_mut().retain(|e| {
        let owner = match e.element() {
            Some(ElementData::ShearWall(w)) => w.lift,
            Some(ElementData::StripFooting(f)) => f.lift,
            _ => String::new(),
        };
        owner.is_empty() || wanted.contains(&e.id)
    });
    changed | (d.entities().len() != before)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file Gambas synced opens with its shear walls, strip footings, stairs and lifts as Gambas left them
    #[test]
    fn opening_keeps_them() {
        let mut files = vec![crate::app::test_base_project()];
        files.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj"));
        for f in files.into_iter().filter(|f| f.exists()) {
            let (p, _) = sumi_file::load(&f).unwrap();
            let before = p.models[0].entities.clone();
            let d = Doc::from_project(p);
            assert_eq!(d.entities().len(), before.len(), "{}", f.display());
            let mut bad = Vec::new();
            for (a, b) in d.entities().iter().zip(&before) {
                if !matches!(a.entity.as_str(), "SHEARWALL" | "STRIPFOOTING" | "STAIR" | "LIFT") {
                    continue;
                }
                let same_pts = a.pts.len() == b.pts.len() && a.pts.iter().zip(&b.pts).all(|(x, y)| (x - y).abs() < 0.005);
                let (ja, jb) = (a.element().map(|x| x.to_json()), b.element().map(|x| x.to_json()));
                let same = match (&ja, &jb) {
                    (Some(x), Some(y)) => x.keys().chain(y.keys()).all(|k| match (x.get(k), y.get(k)) {
                        (Some(serde_json::Value::Number(m)), Some(serde_json::Value::Number(n))) => (m.as_f64().unwrap() - n.as_f64().unwrap()).abs() < 0.005,
                        (m, n) => m == n || (m.and_then(|v| v.as_str()).unwrap_or("") == n.and_then(|v| v.as_str()).unwrap_or("")),
                    }),
                    _ => ja == jb,
                };
                if !same_pts || !same {
                    bad.push(format!("{} {}:\n  rust   {:?} {:?}\n  gambas {:?} {:?}", a.entity, a.id, ja, a.pts, jb, b.pts));
                }
            }
            assert!(bad.is_empty(), "{}: {} differ\n{}", f.display(), bad.len(), bad.iter().take(4).cloned().collect::<Vec<_>>().join("\n"));
        }
    }

    /// A stair between levels 0 and 3 m, with or without a riser and tread of its own
    fn stair_after(set: impl Fn(&mut StairData)) -> StairData {
        let mut p = Project::default();
        for (n, y) in [("Level 0", 0.0), ("Level 1", 3.0)] {
            p.levels.push(sumi_file::model::Level { name: n.into(), elevation: y, height: 3.0, ..Default::default() });
        }
        let mut s = StairData::default();
        set(&mut s);
        let mut e = Entity { entity: "STAIR".into(), id: "1".into(), pts: vec![0.0, 0.0, 0.0], ..Default::default() };
        e.set_element(&ElementData::Stair(s));
        update_stair(&p, &[], &mut e);
        match e.element() {
            Some(ElementData::Stair(s)) => s,
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_stair_reaches_its_level_unless_its_riser_is_its_own() {
        // worked out: to the level, Blondel's tread
        let s = stair_after(|_| {});
        assert!((s.height - 3.0).abs() < 1e-9 && s.count == 17);
        assert!((s.riser - 3.0 / 17.0).abs() < 1e-9 && (s.tread - (0.63 - 6.0 / 17.0)).abs() < 1e-9);
        // its own riser: as many as fit up to the level
        let s = stair_after(|s| s.riser_set = 0.16);
        assert_eq!(s.count, 19);
        assert!((s.height - 19.0 * 0.16).abs() < 1e-9 && (s.riser - 0.16).abs() < 1e-9);
        assert!((s.tread - 0.31).abs() < 1e-9);
        // its own riser and number of them: short of the level, and its own tread; 2R + T outside 0.60-0.66
        let s = stair_after(|s| {
            s.riser_set = 0.17;
            s.risers = 8;
            s.tread_set = 0.25;
        });
        assert!((s.height - 1.36).abs() < 1e-9 && (s.tread - 0.25).abs() < 1e-9);
        assert!(s.problem.contains("2 risers + tread") && s.problem.contains("treads of"), "{}", s.problem);
        assert!(!s.problem.contains("past the level"), "{}", s.problem);
        // more risers than the storey holds: past the level above
        let s = stair_after(|s| {
            s.riser_set = 0.18;
            s.risers = 18;
        });
        assert!(s.problem.contains("past the level above"), "{}", s.problem);
    }

    /// A lift added to the base project builds the core Gambas builds (its walls and footings, by id, points and data)
    #[test]
    fn lift_core_as_gambas() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check");
        let g = dir.join("lift-gambas.designer-proj");
        let base = crate::app::test_base_project();
        if !g.exists() || !base.exists() {
            return;
        }
        let (gp, _) = sumi_file::load(&g).unwrap();
        let theirs: Vec<Entity> = gp.models[0].entities.iter().filter(|e| matches!(e.entity.as_str(), "LIFT" | "SHEARWALL" | "STRIPFOOTING")).cloned().collect();
        let (p, _) = sumi_file::load(&base).unwrap();
        let mut app = crate::app::App::test_with(Doc::from_project(p));
        let r = app.cmd("ADD", &serde_json::json!({"entity": {"entity": "LIFT", "pts": [14.0, 0.0, 3.0], "props": {"bottom": "Level 0", "top": "Roof"}}}));
        assert_eq!(r["ok"], serde_json::json!(true), "{r}");
        let id = r["created"][0].as_str().unwrap().to_string();
        let gid = &theirs[0].id;
        let d = app.doc_ref();
        let mine: Vec<&Entity> = d.entities().iter().filter(|e| e.id == id || e.id.starts_with(&format!("{id}:"))).collect();
        assert_eq!(mine.len(), theirs.len());
        for t in &theirs {
            let want = t.id.replacen(gid.as_str(), &id, 1);
            let m = mine.iter().find(|e| e.id == want).unwrap_or_else(|| panic!("no {want}"));
            assert!(m.pts.len() == t.pts.len() && m.pts.iter().zip(&t.pts).all(|(a, b)| (a - b).abs() < 0.005), "{want}: {:?} / {:?}", m.pts, t.pts);
            let (a, b) = (m.element().unwrap().to_json(), t.element().unwrap().to_json());
            for (k, v) in &b {
                let w = a.get(k);
                let ok = match (v, w) {
                    (serde_json::Value::Number(x), Some(serde_json::Value::Number(y))) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 0.005,
                    (serde_json::Value::String(x), Some(serde_json::Value::String(y))) => x.replace(gid.as_str(), &id) == *y,
                    (serde_json::Value::String(x), None) => x.is_empty(),
                    _ => Some(v) == w,
                };
                assert!(ok, "{want}.{k}: rust {w:?} / gambas {v}");
            }
        }
    }
}
