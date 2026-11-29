//! Conduit and line routes (`Electrical.Route` and what it uses): inside walls and slabs, the user's rules.
//! - Two ends on one wall: straight, or an L, where no opening's void is crossed.
//! - Else up the start's wall, across the slab above in its middle, and down; through the floor when an opening
//!   blocks a rise.
//! - Ends on different storeys: through the slab between them (the lower up its wall, the upper down) or through a
//!   cable shaft (a DUCT with use cables), the shorter.
//!
//! An end is a box (on a wall or a slab) or a unit (`PLUMBFIX`: on its wall at the middle of its height, or on the
//! slab it stands on or hangs from).

use glam::{DVec2, DVec3};
use sumi_file::data::{ElementData, WallData};
use sumi_file::{Entity, Project};

const EPS: f64 = 1e-6;
/// What a conduit needs free each side inside a wall, m
const GAP: f64 = 0.02;
/// A rigid tube's length: one coupling between lengths, m
pub const TUBE_LENGTH: f64 = 3.0;

/// The model and what routing needs of it.
pub struct Router<'a> {
    pub(crate) p: &'a Project,
    pub(crate) ents: &'a [Entity],
    pub(crate) ctx: sumi_geom::Ctx<'a>,
    pieces: std::cell::RefCell<std::collections::HashMap<String, Vec<(f64, f64, f64)>>>,
    index: std::collections::HashMap<&'a str, usize>,
    /// The slabs, decoded once when first asked
    slabs: std::cell::OnceCell<Vec<(usize, sumi_file::data::SlabData)>>,
}

/// Where an end sits: a wall (its entity, along, height over its base) or a slab (its entity, top or bottom)
enum Host<'a> {
    Wall(&'a Entity, WallData),
    Slab(&'a Entity, sumi_file::data::SlabData),
}

pub(crate) fn wall_frame(w: &Entity) -> Option<(DVec3, DVec2, f64)> {
    let p: Vec<DVec3> = w.points().map(DVec3::from).collect();
    if p.len() < 2 {
        return None;
    }
    let u = DVec2::new(p[1].x - p[0].x, p[1].z - p[0].z);
    let l = u.length();
    (l > 1e-9).then(|| (p[0], u / l, l))
}

/// The point of a wall `along` from its start, `height` over its base, `n` toward side A (`WallPoint`)
pub(crate) fn wall_point(w: &Entity, along: f64, height: f64, n: f64) -> DVec3 {
    match wall_frame(w) {
        Some((o, u, _)) => DVec3::new(o.x + u.x * along - u.y * n, o.y + height, o.z + u.y * along + u.x * n),
        None => w.points().next().map(DVec3::from).unwrap_or_default(),
    }
}

/// Whether x, z falls in a slab, in plan (`InSlab`)
pub(crate) fn in_slab(s: &Entity, x: f64, z: f64) -> bool {
    let q: Vec<DVec2> = s.points().take(4).map(|v| DVec2::new(v[0], v[2])).collect();
    if q.len() < 4 {
        return false;
    }
    let p = DVec2::new(x, z);
    let side = |k: usize| (q[(k + 1) % 4] - q[k]).perp_dot(p - q[k]);
    (0..4).all(|k| side(k) >= -1e-9) || (0..4).all(|k| side(k) <= 1e-9)
}

/// The height of a slab's face at x, z: top, bottom or middle (`SlabY`)
pub(crate) fn slab_y(s: &Entity, d: &sumi_file::data::SlabData, x: f64, z: f64, face: &str) -> f64 {
    let q: Vec<DVec3> = s.points().take(4).map(DVec3::from).collect();
    let mut y = q[0].y;
    if q.len() >= 4 {
        let n = (q[2] - q[0]).cross(q[3] - q[1]).normalize_or_zero();
        if n.y.abs() > 1e-9 {
            y = q[0].y - (n.x * (x - q[0].x) + n.z * (z - q[0].z)) / n.y;
        }
    }
    if d.hang == 0 {
        y += d.thickness / 2.0;
    }
    match face {
        "top" => y,
        "middle" => y - d.thickness / 2.0,
        _ => y - d.thickness,
    }
}

/// Without repeated points nor points in the middle of a straight run (`CleanPath`)
pub fn clean(a: &[DVec3]) -> Vec<DVec3> {
    let mut r: Vec<DVec3> = Vec::new();
    for &p in a {
        if r.last().is_none_or(|l| l.distance(p) >= 1e-4) {
            r.push(p);
        }
    }
    loop {
        let Some(i) = (1..r.len().saturating_sub(1)).find(|&i| turn_at(&r, i) < 0.5) else { break };
        r.remove(i);
    }
    r
}

/// How much the path turns at its point i, degrees
fn turn_at(a: &[DVec3], i: usize) -> f64 {
    let (u, v) = ((a[i] - a[i - 1]).normalize_or_zero(), (a[i + 1] - a[i]).normalize_or_zero());
    if u == DVec3::ZERO || v == DVec3::ZERO {
        return 0.0;
    }
    u.dot(v).clamp(-1.0, 1.0).acos().to_degrees()
}

pub fn length(a: &[DVec3]) -> f64 {
    a.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Turns over 5 degrees (`CurvesOf`)
pub fn curves(a: &[DVec3]) -> i64 {
    (1..a.len().saturating_sub(1)).filter(|&i| turn_at(a, i) > 5.0).count() as i64
}

/// What a conduit counts of itself (`Derive`): length, curves, connectors, couplings (none for corrugated)
pub fn derive(c: &mut sumi_file::data::ConduitData, path: &[DVec3]) {
    let l = length(path);
    c.length = (l * 1e4).round() / 1e4;
    c.curves = curves(path);
    c.connectors = 2;
    c.couplings = if c.tube == "corrugated" { 0 } else { ((l / TUBE_LENGTH - 1e-9).ceil() as i64 - 1).max(0) };
}

impl<'a> Router<'a> {
    pub fn new(p: &'a Project, ents: &'a [Entity]) -> Self {
        let index = ents.iter().enumerate().map(|(i, e)| (e.id.as_str(), i)).collect();
        Router { p, ents, ctx: sumi_geom::Ctx::with_entities(p, ents), pieces: Default::default(), index, slabs: Default::default() }
    }

    pub(crate) fn by_id(&self, id: &str) -> Option<&'a Entity> {
        if id.is_empty() {
            return None;
        }
        self.index.get(id).map(|&i| &self.ents[i])
    }

    /// A wall's pieces (from, to, height), kept while routing (`PiecesOf`)
    fn pieces(&self, w: &Entity, d: &WallData) -> Vec<(f64, f64, f64)> {
        if let Some(v) = self.pieces.borrow().get(&w.id) {
            return v.clone();
        }
        let p: Vec<DVec3> = w.points().map(DVec3::from).collect();
        let v = if p.len() >= 2 { sumi_geom::walls::analyze(&self.ctx, &w.id, p[0], p[1], d).pieces } else { vec![] };
        self.pieces.borrow_mut().insert(w.id.clone(), v.clone());
        v
    }

    /// The wall's height at s from its start (`HeadAt`)
    pub(crate) fn head_at(&self, w: &Entity, d: &WallData, s: f64) -> f64 {
        self.pieces(w, d).iter().filter(|k| s >= k.0 - 0.02 && s <= k.1 + 0.02).map(|k| k.2).fold(0.0, f64::max)
    }

    /// Why the rectangle s0..s1 by y0..y1 over the base isn't all solid wall, or None (`WallFits`)
    pub(crate) fn wall_fits(&self, w: &Entity, d: &WallData, s0: f64, s1: f64, y0: f64, y1: f64) -> Option<&'static str> {
        let a = self.pieces(w, d);
        if a.is_empty() {
            return Some("the wall has no length");
        }
        if s0 < a[0].0 - EPS || s1 > a[a.len() - 1].1 + EPS {
            return Some("it falls outside the wall");
        }
        if y0 < -EPS {
            return Some("it starts below the wall");
        }
        let mut any = false;
        for k in &a {
            if k.1 <= s0 + EPS || k.0 >= s1 - EPS {
                continue;
            }
            any = true;
            if y1 > k.2 + EPS {
                return Some("it is above the wall's head there");
            }
        }
        if !any {
            return Some("it falls outside the wall");
        }
        // the openings are a void (the user's rule)
        if !d.openings.is_empty() && d.openings != "none" {
            for o in d.openings.split('|') {
                let x: Vec<&str> = o.split(';').collect();
                let Some(t) = self.p.opening_types.iter().find(|t| t["Name"].as_str() == x.first().copied()) else { continue };
                let f = |k: &str| t[k].as_f64().unwrap_or(0.0);
                let Some(from) = x.get(1).and_then(|v| v.trim().parse::<f64>().ok()) else { continue };
                let sill = x.get(2).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(f("Sill"));
                let (h0, h1, v0, v1) = (from, from + f("Width"), sill, sill + f("Height"));
                if h0 < s1 - EPS && h1 > s0 + EPS && v0 < y1 - EPS && v1 > y0 + EPS {
                    return Some("it is on an opening of the wall: that is a void");
                }
            }
        }
        None
    }

    /// A free unit's slab: above it (up) or the one it stands on (`SlabOf`)
    fn slab_of(&self, e: &Entity, up: bool) -> Option<(&'a Entity, sumi_file::data::SlabData)> {
        let p = DVec3::from(e.points().next()?);
        let mut best: Option<(f64, &Entity, sumi_file::data::SlabData)> = None;
        let slabs = self.slabs.get_or_init(|| {
            self.ents
                .iter()
                .enumerate()
                .filter_map(|(i, e)| match e.element() {
                    Some(ElementData::Slab(s)) if e.entity == "SLAB" => Some((i, s)),
                    _ => None,
                })
                .collect()
        });
        for (k, s) in slabs {
            let (o, s) = (&self.ents[*k], s.clone());
            if !in_slab(o, p.x, p.z) {
                continue;
            }
            let y = if up {
                let y = slab_y(o, &s, p.x, p.z, "bottom") - p.y;
                if y < 1.0 {
                    continue;
                }
                y
            } else {
                let y = (slab_y(o, &s, p.x, p.z, "top") - p.y).abs();
                if y > 0.5 {
                    continue;
                }
                y
            };
            if best.as_ref().is_none_or(|b| y < b.0) {
                best = Some((y, o, s));
            }
        }
        best.map(|b| (b.1, b.2))
    }

    fn is_fix(e: &Entity) -> bool {
        e.entity == "PLUMBFIX"
    }

    /// `EndHost`
    fn host(&self, e: &Entity) -> Option<Host<'a>> {
        let (id, ceiling) = match e.element()? {
            ElementData::ElecBox(b) => (b.host, false),
            ElementData::PlumbFix(f) => (f.wall.clone(), matches!(f.kind.as_str(), "cassette" | "ducted" | "diffuser")),
            _ => return None,
        };
        if let Some(h) = self.by_id(&id) {
            match h.element() {
                Some(ElementData::Wall(w)) => return Some(Host::Wall(h, w)),
                Some(ElementData::Slab(s)) if !Self::is_fix(e) => return Some(Host::Slab(h, s)),
                _ => {}
            }
        }
        if Self::is_fix(e) {
            return self.slab_of(e, ceiling).map(|(h, s)| Host::Slab(h, s));
        }
        None
    }

    /// `EndSide`
    fn side(&self, e: &Entity) -> String {
        match e.element() {
            Some(ElementData::ElecBox(b)) => b.side,
            Some(ElementData::PlumbFix(f)) => {
                if matches!(self.host(e), Some(Host::Wall(..))) {
                    f.side
                } else if matches!(f.kind.as_str(), "cassette" | "ducted" | "diffuser") {
                    "bottom".into()
                } else {
                    "top".into()
                }
            }
            _ => String::new(),
        }
    }

    fn along(e: &Entity) -> f64 {
        match e.element() {
            Some(ElementData::ElecBox(b)) => b.along,
            Some(ElementData::PlumbFix(f)) => f.along,
            _ => 0.0,
        }
    }

    /// The height over its wall's base: the box's, or a unit's middle (`EndHeight`)
    fn height(e: &Entity) -> f64 {
        match e.element() {
            Some(ElementData::ElecBox(b)) => b.height,
            Some(ElementData::PlumbFix(f)) => {
                let (_, _, h, base) = sumi_geom::fixtures::kind_values(&f.kind);
                let ceiling = matches!(f.kind.as_str(), "cassette" | "ducted" | "diffuser");
                let b = if f.lift != 0.0 { f.lift } else if ceiling && f.base != 0.0 { f.base } else { base };
                let h = if f.height > 0.0 { f.height } else { h };
                (b + h / 2.0).max(0.05)
            }
            _ => 0.0,
        }
    }

    /// Where a conduit reaches an end: on its wall's axis, or in its slab's middle (`Anchor`)
    pub fn anchor(&self, e: &Entity) -> DVec3 {
        let p = e.points().next().map(DVec3::from).unwrap_or_default();
        match self.host(e) {
            Some(Host::Wall(w, _)) => wall_point(w, Self::along(e), Self::height(e), 0.0),
            Some(Host::Slab(s, d)) => DVec3::new(p.x, slab_y(s, &d, p.x, p.z, "middle"), p.z),
            None => p,
        }
    }

    /// Where it leaves an end upward (the slab above) or downward (the floor): at its wall's head or base; None if
    /// an opening is in the way, or the box is on the other face of a slab (`ExitPoint`)
    fn exit(&self, e: &Entity, up: bool) -> Option<DVec3> {
        match self.host(e)? {
            Host::Slab(..) => {
                if up == (self.side(e) != "top") {
                    return Some(self.anchor(e));
                }
                if Self::is_fix(e) && up {
                    let p = DVec3::from(e.points().next()?);
                    return self.slab_of(e, true).map(|(o, s)| DVec3::new(p.x, slab_y(o, &s, p.x, p.z, "middle"), p.z));
                }
                None
            }
            Host::Wall(w, d) => {
                let (s, y) = (Self::along(e), Self::height(e));
                if up {
                    let head = self.head_at(w, &d, s);
                    if head <= y {
                        return Some(wall_point(w, s, y, 0.0));
                    }
                    if self.wall_fits(w, &d, s - GAP, s + GAP, y, head).is_some() {
                        return None;
                    }
                    return Some(wall_point(w, s, head, 0.0));
                }
                if y <= 0.0 {
                    return Some(wall_point(w, s, y, 0.0));
                }
                if self.wall_fits(w, &d, s - GAP, s + GAP, 0.0, y).is_some() {
                    return None;
                }
                Some(wall_point(w, s, 0.0, 0.0))
            }
        }
    }

    /// The storey of an end (`LevelOf`): the highest level at or below it
    fn level_of(&self, e: &Entity) -> Option<usize> {
        let y = e.points().next()?[1];
        let mut lv: Vec<f64> = self.p.levels.iter().map(|l| l.elevation).collect();
        lv.sort_by(f64::total_cmp);
        let mut best = if lv.is_empty() { None } else { Some(0) };
        for (i, &l) in lv.iter().enumerate() {
            if l <= y + 0.001 {
                best = Some(i);
            }
        }
        best
    }

    /// Through the slab between two storeys one over the other (`SlabRoute`)
    fn slab_route(&self, a: &Entity, b: &Entity) -> Option<Vec<DVec3>> {
        let (pa, pb) = (self.anchor(a), self.anchor(b));
        let (xa, xb) = if pa.y <= pb.y { (self.exit(a, true)?, self.exit(b, false)?) } else { (self.exit(a, false)?, self.exit(b, true)?) };
        if (xa.y - xb.y).abs() > 0.8 {
            return None;
        }
        Some(clean(&[pa, xa, DVec3::new(xb.x, xa.y, xb.z), xb, pb]))
    }

    /// Through a cable shaft crossing both storeys: the shortest over every shaft and both exits of each end
    /// (`ShaftRoute`)
    fn shaft_route(&self, a: &Entity, b: &Entity) -> Option<Vec<DVec3>> {
        let ea: Vec<DVec3> = [self.exit(a, true), self.exit(a, false)].into_iter().flatten().collect();
        let eb: Vec<DVec3> = [self.exit(b, true), self.exit(b, false)].into_iter().flatten().collect();
        let mut best: Option<(f64, Vec<DVec3>)> = None;
        for o in self.ents {
            let Some(ElementData::Duct(dd)) = o.element() else { continue };
            if dd.usage != "cables" {
                continue;
            }
            let q: Vec<DVec3> = o.points().map(DVec3::from).collect();
            if q.len() < 2 {
                continue;
            }
            let (y0, y1) = (q[0].y.min(q[1].y) - 0.01, q[0].y.max(q[1].y) + 0.01);
            for xa in &ea {
                if xa.y < y0 || xa.y > y1 {
                    continue;
                }
                for xb in &eb {
                    if xb.y < y0 || xb.y > y1 {
                        continue;
                    }
                    let path = clean(&[self.anchor(a), *xa, DVec3::new(q[0].x, xa.y, q[0].z), DVec3::new(q[0].x, xb.y, q[0].z), *xb, self.anchor(b)]);
                    let l = length(&path);
                    if best.as_ref().is_none_or(|b| l < b.0) {
                        best = Some((l, path));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The path from end a to end b by `way` (auto, ceiling, floor, slab, shaft), or why not (`Route`)
    pub fn route(&self, a: &Entity, b: &Entity, way: &str) -> Result<Vec<DVec3>, String> {
        let (pa, pb) = (self.anchor(a), self.anchor(b));
        let (Some(ha), Some(hb)) = (self.host(a), self.host(b)) else {
            return Err("A box that is not on a wall or a slab can't be reached".into());
        };
        if way == "auto" {
            if let (Host::Wall(wa, da), Host::Wall(wb, _)) = (&ha, &hb) {
                if wa.id == wb.id {
                    let (sa, sb, ya, yb) = (Self::along(a), Self::along(b), Self::height(a), Self::height(b));
                    if (ya - yb).abs() < 1e-4 {
                        if self.wall_fits(wa, da, sa.min(sb), sa.max(sb), ya - GAP, ya + GAP).is_none() {
                            return Ok(vec![pa, pb]);
                        }
                    } else if (sa - sb).abs() < 1e-4 {
                        if self.wall_fits(wa, da, sa - GAP, sa + GAP, ya.min(yb), ya.max(yb)).is_none() {
                            return Ok(vec![pa, pb]);
                        }
                    } else {
                        // up or down at a and on at b's height, or the other way
                        if self.wall_fits(wa, da, sa - GAP, sa + GAP, ya.min(yb), ya.max(yb)).is_none()
                            && self.wall_fits(wa, da, sa.min(sb), sa.max(sb), yb - GAP, yb + GAP).is_none()
                        {
                            return Ok(vec![pa, wall_point(wa, sa, yb, 0.0), pb]);
                        }
                        if self.wall_fits(wa, da, sa.min(sb), sa.max(sb), ya - GAP, ya + GAP).is_none()
                            && self.wall_fits(wa, da, sb - GAP, sb + GAP, ya.min(yb), ya.max(yb)).is_none()
                        {
                            return Ok(vec![pa, wall_point(wa, sb, ya, 0.0), pb]);
                        }
                    }
                }
            }
        }
        if way == "shaft" || way == "slab" || (way == "auto" && self.level_of(a) != self.level_of(b)) {
            let mut path = if way != "slab" { self.shaft_route(a, b) } else { None };
            if way != "shaft" {
                if let Some(s) = self.slab_route(a, b) {
                    if path.as_ref().is_none_or(|p| length(&s) <= length(p)) {
                        path = Some(s);
                    }
                }
            }
            return path.ok_or_else(|| match way {
                "shaft" => format!("No cable shaft reaches both {} and {}: place one (a DUCT with use cables) that crosses their storeys", a.id, b.id),
                "slab" => format!("{} and {} are not on two storeys one over the other with a clear way to the slab between them", a.id, b.id),
                _ => format!("{} and {} are on different storeys: next to each other they join through the slab; further apart they need a cable shaft (a DUCT with use cables), or give the points of the conduit", a.id, b.id),
            });
        }
        let ways: &[&str] = if way == "ceiling" || way == "floor" { if way == "ceiling" { &["ceiling"] } else { &["floor"] } } else { &["ceiling", "floor"] };
        for w in ways {
            let up = *w == "ceiling";
            if let (Some(xa), Some(xb)) = (self.exit(a, up), self.exit(b, up)) {
                return Ok(clean(&[pa, xa, xb, pb]));
            }
        }
        Err(format!("No clear way from {} to {}: an opening is in the way. Give the points of the conduit", a.id, b.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The base project's automatic conduits and lines, routed again: the paths Gambas saved.
    #[test]
    fn routes_as_gambas() {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let ents = &p.models[0].entities;
        let r = Router::new(&p, ents);
        let mut bad = Vec::new();
        let mut n = 0;
        for e in ents {
            let Some(ElementData::Conduit(c)) = e.element() else { continue };
            if c.auto == 0 {
                continue;
            }
            let (Some(a), Some(b)) = (r.by_id(&c.from_id), r.by_id(&c.to_id)) else { continue };
            n += 1;
            let saved: Vec<DVec3> = e.points().map(DVec3::from).collect();
            match r.route(a, b, "auto") {
                Ok(path) => {
                    if path.len() != saved.len() || path.iter().zip(&saved).any(|(x, y)| x.distance(*y) > 1e-6) {
                        bad.push(format!("{}: rust {:?}\n   gambas {:?}", e.id, path, saved));
                    }
                }
                Err(why) => bad.push(format!("{}: {why}", e.id)),
            }
        }
        println!("{n} routed");
        // and what each counts of itself
        for e in ents {
            let Some(ElementData::Conduit(c)) = e.element() else { continue };
            let path: Vec<DVec3> = e.points().map(DVec3::from).collect();
            let mut x = c.clone();
            derive(&mut x, &path);
            if (x.length - c.length).abs() > 1e-9 || x.curves != c.curves || x.couplings != c.couplings || x.connectors != c.connectors {
                bad.push(format!("{} counts: rust {} {} {} / gambas {} {} {}", e.id, x.length, x.curves, x.couplings, c.length, c.curves, c.couplings));
            }
        }
        assert!(n > 10 && bad.is_empty(), "\n{}", bad.join("\n"));
    }
}
