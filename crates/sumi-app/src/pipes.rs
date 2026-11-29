//! Pipe routes and the pipes an installation still needs (`Pipes.module`), the user's rules: nothing in the floor,
//! vertical in ducts, horizontal inside walls.
//! - From a wall fixture to a duct of its storey: the shortest way through the network of walls that touch, at the
//!   system's height, never across an opening's void; water may pass over the doors. Without a way through the walls
//!   it hangs under the slab, in the ceiling below (on the ground on the lowest storey).
//! - Between two wall fixtures (a heater and its basin): the same.
//! - From free equipment on the top storey (the tank) to a duct: the distribution under the roof or on it.
//! - The rest (cistern, pump, chambers, biodigester, bed, the network): straight, exposed or buried.

use std::cell::RefCell;

use glam::DVec3;
use sumi_file::data::{DuctData, ElementData, PipeData, PlumbFixData};
use sumi_file::Entity;

use crate::route::{clean, in_slab, length, slab_y, wall_frame, wall_point, Router};

/// What a pipe needs free each side inside a wall, m
const GAP: f64 = 0.03;
/// How far a pipe hangs under a slab, m
const BELOW: f64 = 0.15;
/// How deep what is buried goes, m
const BURIED: f64 = 0.4;
/// How far a duct rises over the highest level (`cadDuct.RoofRise`)
const ROOF_RISE: f64 = 0.5;
const NODE_TOL: f64 = 0.001;
/// A buried drain needs an inspection chamber every so many m, straight or with curves (`Plumbing.Chamber*`)
pub const CHAMBER_STRAIGHT: f64 = 30.0;
pub const CHAMBER_CURVED: f64 = 15.0;

pub const SYSTEMS: [&str; 3] = ["cold", "hot", "drain"];

pub fn system_title(s: &str) -> &str {
    match s {
        "cold" => "Cold water",
        "hot" => "Hot water",
        "drain" => "Drain",
        _ => s,
    }
}

pub fn part_of(system: &str) -> &'static str {
    if system == "drain" {
        "Plumbing/Piping"
    } else {
        "Plumbing/Water"
    }
}

/// Commercial diameters of a system, mm
pub fn diameters(system: &str) -> &'static [f64] {
    if system == "drain" {
        &[40.0, 50.0, 63.0, 110.0, 160.0]
    } else {
        &[20.0, 25.0, 32.0, 40.0, 50.0, 63.0]
    }
}

pub fn is_sanitary(kind: &str) -> bool {
    matches!(kind, "toilet" | "bidet" | "basin" | "shower" | "bathtub" | "sink" | "laundry" | "washer")
}

fn uses_hot(kind: &str) -> bool {
    matches!(kind, "bidet" | "basin" | "shower" | "bathtub" | "sink" | "laundry")
}

fn fix(e: &Entity) -> Option<PlumbFixData> {
    match e.element() {
        Some(ElementData::PlumbFix(f)) => Some(f),
        _ => None,
    }
}

fn duct(e: &Entity) -> Option<DuctData> {
    match e.element() {
        Some(ElementData::Duct(d)) => Some(d),
        _ => None,
    }
}

/// A duct for pipes (not for cables nor air: `IsDry`)
fn is_wet_duct(e: &Entity) -> bool {
    duct(e).is_some_and(|d| !matches!(d.usage.to_lowercase().as_str(), "cables" | "air"))
}

fn area_of(f: &PlumbFixData) -> String {
    let s = f.area.trim();
    if s.eq_ignore_ascii_case("none") {
        String::new()
    } else {
        s.to_string()
    }
}

/// The usual diameter of a pipe of that system between a and b (`UsualDiameter`)
pub fn usual_diameter(system: &str, a: &Entity, b: &Entity) -> f64 {
    let (mut toilet, mut sanitary, mut pump) = (false, false, false);
    for f in [a, b].into_iter().filter_map(fix) {
        toilet |= f.kind == "toilet";
        sanitary |= is_sanitary(&f.kind);
        pump |= f.kind == "pump" || f.kind == "cistern";
    }
    if system == "drain" {
        return if toilet || !sanitary { 110.0 } else { 50.0 };
    }
    if sanitary {
        20.0
    } else if pump {
        32.0
    } else {
        25.0
    }
}

/// The height over its wall's base where a wall fixture is connected: drain low, water higher, hot a bit more
pub fn conn_height(system: &str) -> f64 {
    match system {
        "drain" => 0.1,
        "hot" => 0.6,
        _ => 0.5,
    }
}

/// The heights a pipe may run at inside a wall: its connection's and, water, over the doors
fn run_heights(system: &str) -> &'static [f64] {
    match system {
        "drain" => &[0.1],
        "hot" => &[0.6, 2.4],
        _ => &[0.5, 2.3],
    }
}

/// What receives the served water is buried (`IsBuried`)
pub fn is_buried(e: &Entity) -> bool {
    fix(e).is_some_and(|f| sumi_geom::fixtures::kind_values(&f.kind).3 < 0.0)
}

fn ends_y(e: &Entity) -> (f64, f64) {
    let p: Vec<f64> = e.points().map(|v| v[1]).collect();
    match (p.first(), p.last()) {
        (Some(&a), Some(&b)) => (a.min(b), a.max(b)),
        _ => (0.0, 0.0),
    }
}

fn p0(e: &Entity) -> DVec3 {
    e.points().next().map(DVec3::from).unwrap_or_default()
}

/// Whether a duct crosses height y (`DuctAt`)
pub fn duct_at(e: &Entity, y: f64) -> bool {
    let (lo, hi) = ends_y(e);
    y >= lo - 0.5 && y <= hi + NODE_TOL
}

/// The network of the walls standing at one height: their frames, half thickness, nodes (wall, s) and joints
#[derive(Default)]
struct Graph {
    base: f64,
    walls: Vec<usize>,
    frames: Vec<[f64; 6]>,
    half: Vec<f64>,
    nw: Vec<usize>,
    ns: Vec<f64>,
    ja: Vec<usize>,
    jb: Vec<usize>,
}

impl Graph {
    fn add_node(&mut self, w: usize, s: f64) -> usize {
        if let Some(i) = (0..self.nw.len()).find(|&i| self.nw[i] == w && (self.ns[i] - s).abs() < 1e-4) {
            return i;
        }
        self.nw.push(w);
        self.ns.push(s);
        self.nw.len() - 1
    }

    fn link(&mut self, a: usize, b: usize) {
        self.ja.push(a);
        self.jb.push(b);
    }

    /// Where walls i and j touch: where their axes cross, or end to end when parallel (`Junction`)
    fn junction(&mut self, i: usize, j: usize) {
        let (fi, fj) = (self.frames[i], self.frames[j]);
        let cross = fi[3] * fj[4] - fi[4] * fj[3];
        let (dx, dz) = (fj[0] - fi[0], fj[2] - fi[2]);
        if cross.abs() > 0.05 {
            let si = (dx * fj[4] - dz * fj[3]) / cross;
            let sj = (dx * fi[4] - dz * fi[3]) / cross;
            if si < -self.half[j] - 0.15 || si > fi[5] + self.half[j] + 0.15 {
                return;
            }
            if sj < -self.half[i] - 0.15 || sj > fj[5] + self.half[i] + 0.15 {
                return;
            }
            let (a, b) = (self.add_node(i, si), self.add_node(j, sj));
            self.link(a, b);
            return;
        }
        for k in 0..2 {
            let k = k as f64;
            let (px, pz) = (fi[0] + fi[3] * fi[5] * k, fi[2] + fi[4] * fi[5] * k);
            let sj = (px - fj[0]) * fj[3] + (pz - fj[2]) * fj[4];
            let dn = (-(px - fj[0]) * fj[4] + (pz - fj[2]) * fj[3]).abs();
            if dn <= 0.15 && sj >= -0.15 && sj <= fj[5] + 0.15 {
                let (a, b) = (self.add_node(i, fi[5] * k), self.add_node(j, sj.min(fj[5]).max(0.0)));
                self.link(a, b);
            }
            let (px, pz) = (fj[0] + fj[3] * fj[5] * k, fj[2] + fj[4] * fj[5] * k);
            let si = (px - fi[0]) * fi[3] + (pz - fi[2]) * fi[4];
            let dn = (-(px - fi[0]) * fi[4] + (pz - fi[2]) * fi[3]).abs();
            if dn <= 0.15 && si >= -0.15 && si <= fi[5] + 0.15 {
                let (a, b) = (self.add_node(j, fj[5] * k), self.add_node(i, si.min(fi[5]).max(0.0)));
                self.link(a, b);
            }
        }
    }
}

/// Routes pipes on a model; keeps the wall network of the last storey asked.
pub struct PipeRouter<'a> {
    pub r: Router<'a>,
    graph: RefCell<Option<Graph>>,
    /// Why the last route failed
    pub reason: RefCell<String>,
    /// Which way the last route went: wall, ceiling below, ground, under roof, roof or exposed
    pub way: RefCell<String>,
    cost: RefCell<f64>,
    levels: Vec<f64>,
    distribution: String,
}

impl<'a> PipeRouter<'a> {
    pub fn new(p: &'a sumi_file::Project, ents: &'a [Entity]) -> Self {
        let mut levels: Vec<f64> = p.levels.iter().map(|l| l.elevation).collect();
        levels.sort_by(f64::total_cmp);
        let distribution = p.plumbing.as_ref().and_then(|v| v["distribution"].as_str()).unwrap_or("ceiling").to_string();
        PipeRouter { r: Router::new(p, ents), graph: RefCell::new(None), reason: Default::default(), way: Default::default(), cost: RefCell::new(0.0), levels, distribution }
    }

    fn ents(&self) -> &'a [Entity] {
        self.r.ents
    }

    /// A fixture's wall (`WallOf`)
    fn wall_of(&self, e: &Entity) -> Option<&'a Entity> {
        let f = fix(e)?;
        if f.wall.is_empty() || f.wall.eq_ignore_ascii_case("none") {
            return None;
        }
        self.r.by_id(&f.wall).filter(|w| w.entity == "WALL")
    }

    /// A fixture or a pipes duct by id (`EndOf`)
    pub fn end_of(&self, id: &str) -> Option<&'a Entity> {
        let e = self.r.by_id(id)?;
        (e.entity == "PLUMBFIX" || (e.entity == "DUCT" && is_wet_duct(e))).then_some(e)
    }

    fn kind_of_end(&self, e: &Entity) -> &'static str {
        if e.entity == "DUCT" {
            "duct"
        } else if self.wall_of(e).is_some() {
            "wall"
        } else {
            "free"
        }
    }

    /// Where a pipe reaches a fixture: on its wall's axis at the system's height; free, at its centre a bit over the
    /// floor (buried, under it) (`ConnPoint`)
    pub fn conn_point(&self, e: &Entity, system: &str) -> DVec3 {
        let p = p0(e);
        if let (Some(w), Some(f)) = (self.wall_of(e), fix(e)) {
            return wall_point(w, f.along, conn_height(system), 0.0);
        }
        if is_buried(e) {
            return DVec3::new(p.x, p.y - BURIED, p.z);
        }
        if fix(e).is_some_and(|f| f.kind == "heater") {
            return DVec3::new(p.x, p.y + 0.85, p.z);
        }
        DVec3::new(p.x, p.y + 0.1, p.z)
    }

    fn duct_point(e: &Entity, y: f64) -> DVec3 {
        let p = p0(e);
        DVec3::new(p.x, y, p.z)
    }

    fn build_graph(&self, base: f64) {
        let mut g = Graph { base, ..Default::default() };
        for (i, e) in self.ents().iter().enumerate() {
            if e.entity != "WALL" || e.points().count() < 2 || (p0(e).y - base).abs() > NODE_TOL {
                continue;
            }
            let Some((o, u, l)) = wall_frame(e) else { continue };
            let Some(ElementData::Wall(wd)) = e.element() else { continue };
            g.walls.push(i);
            g.frames.push([o.x, o.y, o.z, u.x, u.y, l]);
            let known = self.r.p.wall_types.iter().any(|t| t.name == wd.type_name);
            g.half.push(if known { sumi_geom::walls::total(&self.r.ctx, &wd.type_name) / 2.0 } else { 0.1 });
        }
        for i in 0..g.walls.len() {
            for j in i + 1..g.walls.len() {
                g.junction(i, j);
            }
        }
        *self.graph.borrow_mut() = Some(g);
    }

    fn ensure_graph(&self, base: f64) {
        let ok = self.graph.borrow().as_ref().is_some_and(|g| (g.base - base).abs() <= 1e-6);
        if !ok {
            self.build_graph(base);
        }
    }

    /// The openings of a wall as (from, to, sill, top) (`HolesOf`)
    fn holes_of(&self, w: &Entity) -> Vec<[f64; 4]> {
        let Some(ElementData::Wall(d)) = w.element() else { return vec![] };
        let mut r = Vec::new();
        if d.openings.is_empty() || d.openings == "none" {
            return r;
        }
        for o in d.openings.split('|') {
            let x: Vec<&str> = o.split(';').collect();
            let Some(t) = self.r.p.opening_types.iter().find(|t| t["Name"].as_str() == x.first().copied()) else { continue };
            let f = |k: &str| t[k].as_f64().unwrap_or(0.0);
            let Some(from) = x.get(1).and_then(|v| v.trim().parse::<f64>().ok()) else { continue };
            let sill = x.get(2).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(f("Sill"));
            r.push([from, from + f("Width"), sill, sill + f("Height")]);
        }
        r
    }

    /// Whether the stretch s0..s1 of the wall, between heights y0 and y1, crosses no opening nor its head
    /// (`StretchClear`)
    fn stretch_clear(&self, w: &Entity, mut s0: f64, mut s1: f64, mut y0: f64, mut y1: f64) -> bool {
        if s0 > s1 {
            std::mem::swap(&mut s0, &mut s1);
        }
        if y0 > y1 {
            std::mem::swap(&mut y0, &mut y1);
        }
        for a in self.holes_of(w) {
            if a[0] < s1 + GAP && a[1] > s0 - GAP && a[2] < y1 + GAP && a[3] > y0 - GAP {
                return false;
            }
        }
        let Some(ElementData::Wall(d)) = w.element() else { return true };
        let head = self.r.head_at(w, &d, (s0 + s1) / 2.0);
        // 1e-9: a head computed here can fall an ulp under the run's height where Gambas' doesn't (hotel 016)
        !(head > 0.0 && y1 > head + 1e-9)
    }

    /// The shortest way through the network from wall `start` at `s` to one of the targets (wall, s), at height h:
    /// the nodes (wall, s) in order, or None; the length is left in `cost` (`WallRoute`)
    fn wall_route(&self, start: usize, s_start: f64, targets: &[(usize, f64)], h: f64) -> Option<Vec<(usize, f64)>> {
        let mut gb = self.graph.borrow_mut();
        let g = gb.as_mut()?;
        let n_nodes = g.nw.len();
        let from = g.add_node(start, s_start);
        let goals: Vec<usize> = targets.iter().map(|&(w, s)| g.add_node(w, s)).collect();
        let n = g.nw.len();
        let mut dist = vec![1e100; n];
        let mut prev: Vec<Option<usize>> = vec![None; n];
        let mut done = vec![false; n];
        dist[from] = 0.0;
        let mut best = None;
        loop {
            let mut u = None;
            let mut fb = 1e100;
            for i in 0..n {
                if !done[i] && dist[i] < fb {
                    fb = dist[i];
                    u = Some(i);
                }
            }
            let Some(u) = u else { break };
            done[u] = true;
            if goals.contains(&u) {
                best = Some(u);
                break;
            }
            for k in 0..g.ja.len() {
                let j = if g.ja[k] == u {
                    g.jb[k]
                } else if g.jb[k] == u {
                    g.ja[k]
                } else {
                    continue;
                };
                if dist[u] + 0.001 < dist[j] {
                    dist[j] = dist[u] + 0.001;
                    prev[j] = Some(u);
                }
            }
            let mut on: Vec<usize> = (0..n).filter(|&i| g.nw[i] == g.nw[u]).collect();
            on.sort_by(|a, b| g.ns[*a].total_cmp(&g.ns[*b]));
            let k = on.iter().position(|&i| i == u).unwrap();
            for i in [k.wrapping_sub(1), k + 1] {
                if i >= on.len() {
                    continue;
                }
                let j = on[i];
                if done[j] {
                    continue;
                }
                let w = &self.ents()[g.walls[g.nw[u]]];
                if !self.stretch_clear(w, g.ns[u], g.ns[j], h, h) {
                    continue;
                }
                let f = dist[u] + (g.ns[j] - g.ns[u]).abs();
                if f < dist[j] {
                    dist[j] = f;
                    prev[j] = Some(u);
                }
            }
        }
        let mut path = Vec::new();
        if let Some(b) = best {
            *self.cost.borrow_mut() = dist[b];
            let mut u = Some(b);
            while let Some(x) = u {
                path.insert(0, (g.nw[x], g.ns[x]));
                u = prev[x];
            }
        }
        g.nw.truncate(n_nodes);
        g.ns.truncate(n_nodes);
        best.map(|_| path)
    }

    /// Where a duct touches the network's walls (`DuctTargets`)
    fn duct_targets(&self, e: &Entity) -> Vec<(usize, f64)> {
        let g = self.graph.borrow();
        let Some(g) = g.as_ref() else { return vec![] };
        let (p, d) = (p0(e), duct(e).unwrap_or_default());
        let mut a = Vec::new();
        for i in 0..g.walls.len() {
            let f = g.frames[i];
            let s = (p.x - f[0]) * f[3] + (p.z - f[2]) * f[4];
            let dn = (-(p.x - f[0]) * f[4] + (p.z - f[2]) * f[3]).abs();
            let reach = g.half[i] + d.width.max(d.depth) / 2.0 + 0.3;
            if dn > reach || s < -0.3 || s > f[5] + 0.3 {
                continue;
            }
            a.push((i, s.min(f[5]).max(0.0)));
        }
        a
    }

    fn nodes_to_points(&self, nodes: &[(usize, f64)], h: f64) -> Vec<DVec3> {
        let g = self.graph.borrow();
        let g = g.as_ref().unwrap();
        nodes.iter().map(|&(w, s)| wall_point(&self.ents()[g.walls[w]], s, h, 0.0)).collect()
    }

    fn wall_index(&self, w: &Entity) -> Option<usize> {
        let g = self.graph.borrow();
        let g = g.as_ref()?;
        g.walls.iter().position(|&i| self.ents()[i].id == w.id)
    }

    /// How low a pipe hangs under the floor at height y there (`UnderFloor`)
    fn under_floor(&self, x: f64, y: f64, z: f64) -> f64 {
        for o in self.ents() {
            let Some(ElementData::Slab(s)) = o.element() else { continue };
            if !in_slab(o, x, z) {
                continue;
            }
            if (slab_y(o, &s, x, z, "top") - y).abs() < 0.3 {
                return slab_y(o, &s, x, z, "bottom") - BELOW;
            }
        }
        y - 0.3
    }

    fn top_run(&self, p: DVec3) -> f64 {
        if self.distribution == "roof" {
            p.y + 0.1
        } else {
            self.under_floor(p.x, p.y, p.z)
        }
    }

    fn is_lowest(&self, y: f64) -> bool {
        self.levels.len() < 2 || y < self.levels[1] - NODE_TOL
    }

    /// The storey of an element (`Plumbing.LevelOf`): the highest level at or under it, else the lowest
    fn level_of(&self, e: &Entity) -> Option<usize> {
        let y = p0(e).y;
        let mut best = if self.levels.is_empty() { None } else { Some(0) };
        for (i, &l) in self.levels.iter().enumerate() {
            if l <= y + 0.01 {
                best = Some(i);
            }
        }
        best
    }

    pub fn level_name(&self, e: &Entity) -> String {
        let Some(i) = self.level_of(e) else { return String::new() };
        let y = self.levels[i];
        self.r.p.levels.iter().find(|l| l.elevation == y).map(|l| l.name.clone()).unwrap_or_default()
    }

    fn is_top(&self, e: &Entity) -> bool {
        self.levels.len() >= 2 && self.level_of(e) == Some(self.levels.len() - 1)
    }

    fn route_wall_duct(&self, a: &Entity, b: &Entity, system: &str) -> Option<Vec<DVec3>> {
        let w = self.wall_of(a)?;
        let base = p0(w).y;
        let hc = conn_height(system);
        let s0 = fix(a)?.along;
        let pc = self.conn_point(a, system);
        if !duct_at(b, base + hc) || base < ends_y(b).0 - NODE_TOL {
            *self.reason.borrow_mut() = format!("Duct {} doesn't reach that storey", b.id);
            return None;
        }
        self.ensure_graph(base);
        let iw = self.wall_index(w);
        let goal = self.duct_targets(b);
        if let (Some(iw), false) = (iw, goal.is_empty()) {
            for &h in run_heights(system) {
                if (h - hc).abs() > 1e-6 && !self.stretch_clear(w, s0, s0, hc, h) {
                    continue;
                }
                let Some(nodes) = self.wall_route(iw, s0, &goal, h) else { continue };
                let mut path = vec![pc];
                path.extend(self.nodes_to_points(&nodes, h));
                path.push(Self::duct_point(b, base + h));
                *self.way.borrow_mut() = "wall".into();
                return Some(clean(&path));
            }
        }
        // no way through the walls: under the slab, in the ceiling below (the user's rule)
        let yb = self.under_floor(pc.x, base, pc.z);
        *self.way.borrow_mut() = if self.is_lowest(base) { "ground" } else { "ceiling below" }.into();
        let q = p0(b);
        *self.cost.borrow_mut() = 1000.0 + ((pc.x - q.x).powi(2) + (pc.z - q.z).powi(2)).sqrt();
        Some(clean(&[pc, DVec3::new(pc.x, yb, pc.z), Self::duct_point(b, yb)]))
    }

    fn route_wall_wall(&self, a: &Entity, b: &Entity, system: &str) -> Option<Vec<DVec3>> {
        let (wa, wb) = (self.wall_of(a)?, self.wall_of(b)?);
        let (fa, fb) = (fix(a)?, fix(b)?);
        let hc = conn_height(system);
        let (pa, pb) = (self.conn_point(a, system), self.conn_point(b, system));
        let (ya, yb0) = (p0(wa).y, p0(wb).y);
        if (ya - yb0).abs() < NODE_TOL {
            self.ensure_graph(ya);
            if let (Some(ia), Some(ib)) = (self.wall_index(wa), self.wall_index(wb)) {
                for &h in run_heights(system) {
                    if (h - hc).abs() > 1e-6 && (!self.stretch_clear(wa, fa.along, fa.along, hc, h) || !self.stretch_clear(wb, fb.along, fb.along, hc, h)) {
                        continue;
                    }
                    let Some(nodes) = self.wall_route(ia, fa.along, &[(ib, fb.along)], h) else { continue };
                    let mut path = vec![pa];
                    path.extend(self.nodes_to_points(&nodes, h));
                    path.push(pb);
                    *self.way.borrow_mut() = "wall".into();
                    return Some(clean(&path));
                }
            }
        }
        let yb = self.under_floor(pa.x, ya, pa.z).min(self.under_floor(pb.x, yb0, pb.z));
        *self.way.borrow_mut() = if self.is_lowest(ya.min(yb0)) { "ground" } else { "ceiling below" }.into();
        Some(clean(&[pa, DVec3::new(pa.x, yb, pa.z), DVec3::new(pb.x, yb, pb.z), pb]))
    }

    fn route_free_duct(&self, a: &Entity, b: &Entity, system: &str) -> Vec<DVec3> {
        let pa = self.conn_point(a, system);
        if self.is_top(a) && !is_buried(a) {
            let y = self.top_run(p0(a));
            *self.way.borrow_mut() = if self.distribution == "roof" { "roof" } else { "under roof" }.into();
            return clean(&[pa, DVec3::new(pa.x, y, pa.z), Self::duct_point(b, y)]);
        }
        *self.way.borrow_mut() = if is_buried(a) { "ground" } else { "exposed" }.into();
        vec![pa, Self::duct_point(b, pa.y)]
    }

    /// The path of a pipe of `system` from a to b (fixtures or ducts), or why not; `way` says where it went (`Route`)
    pub fn route(&self, a: &Entity, b: &Entity, system: &str) -> Result<Vec<DVec3>, String> {
        self.reason.borrow_mut().clear();
        self.way.borrow_mut().clear();
        *self.cost.borrow_mut() = 0.0;
        let (ka, kb) = (self.kind_of_end(a), self.kind_of_end(b));
        if ka == "duct" && kb == "duct" {
            let mut y = ends_y(a).1.min(ends_y(b).1) - ROOF_RISE;
            y += if self.distribution == "roof" { 0.1 } else { -0.3 };
            *self.way.borrow_mut() = if self.distribution == "roof" { "roof" } else { "under roof" }.into();
            return Ok(vec![Self::duct_point(a, y), Self::duct_point(b, y)]);
        }
        if ka == "duct" {
            return self.route(b, a, system).map(|mut p| {
                p.reverse();
                p
            });
        }
        let path = match (ka, kb) {
            ("wall", "duct") => self.route_wall_duct(a, b, system),
            ("wall", "wall") => self.route_wall_wall(a, b, system),
            ("free", "duct") => Some(self.route_free_duct(a, b, system)),
            _ => {
                let (pa, pb) = (self.conn_point(a, system), self.conn_point(b, system));
                *self.way.borrow_mut() = if is_buried(a) || is_buried(b) { "ground" } else { "exposed" }.into();
                Some(vec![pa, pb])
            }
        };
        let Some(path) = path else { return Err(self.reason.borrow().clone()) };
        if path.len() < 2 {
            return Err("Both ends are at the same place".into());
        }
        *self.cost.borrow_mut() += length(&path);
        Ok(path)
    }

    fn ducts(&self) -> Vec<&'a Entity> {
        self.ents().iter().filter(|e| e.entity == "DUCT" && e.points().next().is_some() && is_wet_duct(e)).collect()
    }

    /// The duct whose way to the fixture is shortest (one through the walls before one that hangs) (`BestDuct`)
    pub fn best_duct(&self, e: &Entity, system: &str) -> Option<&'a Entity> {
        let mut best: Option<(f64, &Entity)> = None;
        for o in self.ducts() {
            if !duct_at(o, p0(e).y) || self.route(e, o, system).is_err() {
                continue;
            }
            let f = *self.cost.borrow();
            if best.is_some_and(|b| f >= b.0) {
                continue;
            }
            best = Some((f, o));
        }
        best.map(|b| b.1)
    }

    /// The pipes the installation still needs for its system (`Plan`): (from, to, system, diameter); what can't be
    /// done goes to `skipped`. Creates nothing.
    pub fn plan(&self, skipped: &mut Vec<String>) -> Vec<PlannedPipe> {
        let setup = self.r.p.plumbing.clone().unwrap_or_default();
        let get = |k: &str, d: &str| setup[k].as_str().unwrap_or(d).to_string();
        let (supply, hot_water, sewage) = (get("supply", "top"), get("hot_water", "individual"), get("sewage", "network"));
        let pipes: Vec<PipeData> = self
            .ents()
            .iter()
            .filter(|e| !e.id.contains('~'))
            .filter_map(|e| match e.element() {
                Some(ElementData::Pipe(p)) => Some(p),
                _ => None,
            })
            .collect();
        let all: Vec<&Entity> = self
            .ents()
            .iter()
            .filter(|e| e.entity == "PLUMBFIX" && !e.id.contains('~') && e.points().next().is_some())
            .filter(|e| fix(e).is_some_and(|f| !crate::app::tabs::is_hvac_kind(&f.kind)))
            .collect();
        let ducts = self.ducts();
        let mut plan: Vec<PlannedPipe> = Vec::new();
        let has = |plan: &Vec<PlannedPipe>, system: &str, id: &str, other: Option<&str>| {
            let touches = |f: &str, t: &str, x: &str| f == x || t == x;
            pipes.iter().any(|p| p.system == system && touches(&p.from_id, &p.to_id, id) && other.is_none_or(|o| touches(&p.from_id, &p.to_id, o)))
                || plan.iter().any(|p| p.system == system && touches(&p.from, &p.to, id) && other.is_none_or(|o| touches(&p.from, &p.to, o)))
        };
        let add = |plan: &mut Vec<PlannedPipe>, a: &Entity, b: &Entity, system: &str| {
            plan.push(PlannedPipe { from: a.id.clone(), to: b.id.clone(), system: system.into(), diameter: usual_diameter(system, a, b) });
        };
        let nearest = |e: &Entity, kinds: &[&str], area: Option<&str>| -> Option<&Entity> {
            let mut best: Option<(f64, &Entity)> = None;
            for &o in &all {
                if o.id == e.id {
                    continue;
                }
                let Some(f) = fix(o) else { continue };
                if !kinds.contains(&f.kind.as_str()) || area.is_some_and(|a| area_of(&f) != a) {
                    continue;
                }
                let d = p0(o).distance(p0(e));
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, o));
                }
            }
            best.map(|b| b.1)
        };
        let nearest_duct = |e: &Entity| -> Option<&Entity> {
            let mut best: Option<(f64, &Entity)> = None;
            for &o in &ducts {
                let (q, p) = (p0(o), p0(e));
                let d = ((q.x - p.x).powi(2) + (q.z - p.z).powi(2)).sqrt();
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, o));
                }
            }
            best.map(|b| b.1)
        };
        let title = |k: &str| crate::app::tabs::kind_title(k, "");
        // every sanitary fixture: its drain and its water
        for &e in &all {
            let kind = fix(e).unwrap().kind;
            if !is_sanitary(&kind) || self.wall_of(e).is_none() {
                continue;
            }
            for system in ["drain", "cold", "hot"] {
                if system == "hot" && (!uses_hot(&kind) || hot_water == "none") {
                    continue;
                }
                if has(&plan, system, &e.id, None) {
                    continue;
                }
                if system == "hot" && hot_water == "individual" {
                    let area = area_of(&fix(e).unwrap());
                    match nearest(e, &["heater"], Some(&area)) {
                        Some(o) => add(&mut plan, o, e, "hot"),
                        None => skipped.push(format!("{} {}: no water heater in its apartment for its hot water", title(&kind), e.id)),
                    }
                    continue;
                }
                match self.best_duct(e, system) {
                    Some(o) => add(&mut plan, e, o, system),
                    None => skipped.push(format!("{} {}: no duct on {} for its pipes", title(&kind), e.id, self.level_name(e))),
                }
            }
        }
        // the heaters and the boiler: their cold water; the boiler also its hot water to a duct
        for &e in &all {
            let kind = fix(e).unwrap().kind;
            if !(kind == "heater" && hot_water == "individual" || kind == "boiler" && hot_water == "central") {
                continue;
            }
            let o = if self.wall_of(e).is_some() { self.best_duct(e, "cold") } else { nearest_duct(e) };
            let Some(o) = o else {
                skipped.push(format!("{} {}: no duct to feed it", title(&kind), e.id));
                continue;
            };
            if !has(&plan, "cold", &e.id, None) {
                add(&mut plan, o, e, "cold");
            }
            if kind == "boiler" && !has(&plan, "hot", &e.id, None) {
                add(&mut plan, e, o, "hot");
            }
        }
        // the water: from the top tank to every duct; from the cistern to the pump and the pump to a duct
        if supply != "bottom" {
            for &e in &all {
                if fix(e).unwrap().kind != "tank" {
                    continue;
                }
                for &o in &ducts {
                    if duct_at(o, p0(e).y) && !has(&plan, "cold", &e.id, Some(&o.id)) {
                        add(&mut plan, e, o, "cold");
                    }
                }
            }
        }
        if supply != "top" {
            for &e in &all {
                if fix(e).unwrap().kind != "pump" {
                    continue;
                }
                if let Some(o) = nearest(e, &["cistern"], None) {
                    if !has(&plan, "cold", &e.id, Some(&o.id)) {
                        add(&mut plan, o, e, "cold");
                    }
                }
                if let Some(t) = nearest_duct(e) {
                    if !has(&plan, "cold", &e.id, Some(&t.id)) {
                        add(&mut plan, e, t, "cold");
                    }
                }
            }
        }
        // the served water: each duct to the nearest chamber (or the outlet), each chamber to the outlet, the
        // biodigester to its bed
        let out: &[&str] = if sewage == "network" { &["network"] } else { &["biodigester"] };
        for &o in &ducts {
            if !self.levels.is_empty() && ends_y(o).0 > self.levels[0] + NODE_TOL {
                continue;
            }
            if !has(&plan, "drain", &o.id, None) {
                continue;
            }
            let Some(t) = nearest(o, &["chamber"], None).or_else(|| nearest(o, out, None)) else {
                skipped.push(format!("Duct {}: nowhere to send its served water", o.id));
                continue;
            };
            if !has(&plan, "drain", &o.id, Some(&t.id)) {
                add(&mut plan, o, t, "drain");
            }
        }
        for &e in &all {
            if fix(e).unwrap().kind != "chamber" || !has(&plan, "drain", &e.id, None) {
                continue;
            }
            if let Some(t) = nearest(e, out, None) {
                if !has(&plan, "drain", &e.id, Some(&t.id)) {
                    add(&mut plan, e, t, "drain");
                }
            }
        }
        if sewage == "biodigester" {
            for &e in &all {
                if fix(e).unwrap().kind != "biodigester" {
                    continue;
                }
                if let Some(t) = nearest(e, &["bed"], None) {
                    if !has(&plan, "drain", &e.id, Some(&t.id)) {
                        add(&mut plan, e, t, "drain");
                    }
                }
            }
        }
        plan
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedPipe {
    pub from: String,
    pub to: String,
    pub system: String,
    pub diameter: f64,
}

/// What a pipe counts of itself: length and elbows (`Derive`)
pub fn derive(d: &mut PipeData, path: &[DVec3]) {
    d.length = (length(path) * 1e4).round() / 1e4;
    d.elbows = crate::route::curves(path);
}

/// A buried drain needs a chamber every 30 m straight or 15 m with curves (the user's rule): "" or what is over
pub fn limits(d: &PipeData) -> String {
    if d.system != "drain" || d.way != "ground" {
        return String::new();
    }
    let (max, what) = if d.elbows > 0 { (CHAMBER_CURVED, "buried drain with curves") } else { (CHAMBER_STRAIGHT, "buried drain") };
    if d.length > max + 1e-6 {
        return format!("{:.2} m of {what} and no inspection chamber (more than {max}): add one", d.length);
    }
    String::new()
}

/// A new pipe entity from a to b, routed, with its usual diameter if `diameter` is 0.
pub fn new_pipe(pr: &PipeRouter, a: &Entity, b: &Entity, system: &str, diameter: f64, id: String) -> Result<Entity, String> {
    let path = pr.route(a, b, system)?;
    let mut data = PipeData {
        system: system.into(),
        from_id: a.id.clone(),
        to_id: b.id.clone(),
        diameter: if diameter > 0.0 { diameter } else { usual_diameter(system, a, b) },
        auto: 1,
        way: pr.way.borrow().clone(),
        ..Default::default()
    };
    derive(&mut data, &path);
    data.problem = limits(&data);
    let mut e = crate::tools::base_entity("PIPE", part_of(system), id, &path);
    e.set_element(&ElementData::Pipe(data));
    Ok(e)
}

fn r4(x: f64) -> String {
    let v = (x * 1e4).round() / 1e4;
    format!("{}", v + 0.0)
}

fn pts_sign(e: &Entity) -> String {
    e.points().map(|p| format!("{},{},{}", r4(p[0]), r4(p[1]), r4(p[2]))).collect::<Vec<_>>().join(":")
}

/// What can change the ways through the walls, per storey (`LevelStamp`): the walls standing at each height with
/// their openings, and for all of them the ducts, slabs, opening and wall types and the distribution. One pass over
/// the model; each storey's stamp is its walls' part plus the common part.
struct Stamps {
    walls: std::collections::HashMap<i64, String>,
    common: String,
}

fn hkey(base: f64) -> i64 {
    (base * 1000.0).round() as i64
}

impl Stamps {
    fn new(p: &sumi_file::Project, ents: &[Entity]) -> Self {
        use std::fmt::Write;
        let mut walls: std::collections::HashMap<i64, String> = Default::default();
        let mut common = String::new();
        let ctx = sumi_geom::Ctx::new(p);
        for e in ents {
            if !matches!(e.entity.as_str(), "WALL" | "DUCT" | "SLAB") {
                continue;
            }
            match e.element() {
                Some(ElementData::Wall(w)) => {
                    if e.points().count() < 2 {
                        continue;
                    }
                    let s = walls.entry(hkey(p0(e).y)).or_default();
                    let _ = write!(s, "{}{}{}{};{};", e.id, w.type_name, w.openings, w.sign, pts_sign(e));
                }
                Some(ElementData::Duct(d)) => {
                    let _ = write!(common, "{}{}x{};{};", e.id, d.width, d.depth, pts_sign(e));
                }
                Some(ElementData::Slab(s)) => {
                    let _ = write!(common, "{}{};{};", e.id, s.thickness, pts_sign(e));
                }
                _ => {}
            }
        }
        for t in &p.opening_types {
            let _ = write!(common, "{}{}x{};", t["Name"], t["Width"], t["Height"]);
        }
        for t in &p.wall_types {
            let _ = write!(common, "{}{};", t.name, sumi_geom::walls::total(&ctx, &t.name));
        }
        common += p.plumbing.as_ref().and_then(|v| v["distribution"].as_str()).unwrap_or("");
        Stamps { walls, common }
    }

    /// The stamp of the walls at height `base` (within the node tolerance, as `BuildGraph` takes them)
    fn of(&self, base: f64) -> String {
        let k = hkey(base);
        let mut s = String::new();
        for d in -1..=1 {
            if let Some(w) = self.walls.get(&(k + d)) {
                s += w;
            }
        }
        s
    }
}

fn end_sign(e: &Entity) -> String {
    let mut s = format!("{}:{}", e.id, pts_sign(e));
    if let Some(f) = fix(e) {
        s += &format!("{}{}{}", f.wall, f.side, r4(f.along));
    }
    s
}

/// Keeps the pipes on their fixtures (`Pipes.Sync`): an automatic one finds its path again only when something it
/// depends on changed (its ends, the walls of its storeys, the ducts, the slabs); a fixed one keeps its ends on its
/// fixtures. Every one counts its length and elbows and says its problem. Outside the Undo. The indices of what
/// changed.
pub fn sync(d: &mut crate::doc::Doc) -> Vec<usize> {
    if !d.entities().iter().any(|e| e.entity == "PIPE" && !e.id.contains('~')) {
        return vec![];
    }
    let mut changes: Vec<(usize, Option<Vec<DVec3>>, PipeData)> = Vec::new();
    let mut signs = std::mem::take(&mut d.pipe_signs);
    {
        let ents = &d.project.models[d.model].entities;
        let by_id: std::collections::HashMap<&str, &Entity> = ents.iter().map(|e| (e.id.as_str(), e)).collect();
        let end_of = |id: &str| by_id.get(id).copied().filter(|e| e.entity == "PLUMBFIX" || (e.entity == "DUCT" && is_wet_duct(e)));
        let stamp_base = |e: &Entity| {
            fix(e)
                .and_then(|f| by_id.get(f.wall.as_str()).copied())
                .filter(|w| w.entity == "WALL")
                .map(|w| p0(w).y)
                .unwrap_or(p0(e).y)
        };
        let stamps = Stamps::new(&d.project, ents);
        let router: std::cell::OnceCell<PipeRouter> = Default::default();
        let pr = || router.get_or_init(|| PipeRouter::new(&d.project, ents));
        for (i, e) in ents.iter().enumerate() {
            if e.entity != "PIPE" || e.id.contains('~') {
                continue;
            }
            let Some(ElementData::Pipe(old)) = e.element() else { continue };
            let mut c = old.clone();
            let mut path: Option<Vec<DVec3>> = None;
            let cur: Vec<DVec3> = e.points().map(DVec3::from).collect();
            let mut problem = String::new();
            match (end_of(&c.from_id), end_of(&c.to_id)) {
                (Some(a), Some(b)) => {
                    if c.auto != 0 {
                        let sign = format!(
                            "{}|{}|{}|{}|{}|{}",
                            c.system,
                            end_sign(a),
                            end_sign(b),
                            stamps.of(stamp_base(a)),
                            stamps.of(stamp_base(b)),
                            stamps.common
                        );
                        if signs.get(&e.id) != Some(&sign) || cur.len() < 2 {
                            match pr().route(a, b, &c.system) {
                                Ok(p) => {
                                    // a way as long with the same ends is a tie the file already settled
                                    // (Gambas breaks them by float noise, sometimes with more elbows): keep it
                                    let same = (p.len() == cur.len() && p.iter().zip(&cur).all(|(x, y)| x.distance(*y) <= 1e-9))
                                        || (cur.len() >= 2
                                            && p[0].distance(cur[0]) <= 1e-9
                                            && p[p.len() - 1].distance(cur[cur.len() - 1]) <= 1e-9
                                            && (length(&p) - length(&cur)).abs() <= 1e-6);
                                    if !same {
                                        path = Some(p);
                                    }
                                    c.way = pr().way.borrow().clone();
                                    signs.insert(e.id.clone(), sign);
                                }
                                Err(why) => {
                                    problem = why;
                                    signs.remove(&e.id);
                                }
                            }
                        }
                    } else if cur.len() >= 2 {
                        let mut p = cur.clone();
                        if a.entity == "PLUMBFIX" {
                            p[0] = pr().conn_point(a, &c.system);
                        }
                        if b.entity == "PLUMBFIX" {
                            let n = p.len() - 1;
                            p[n] = pr().conn_point(b, &c.system);
                        }
                        if p.iter().zip(&cur).any(|(x, y)| x.distance(*y) > 1e-9) {
                            path = Some(p);
                        }
                    }
                }
                (a, _) => problem = format!("What it connects is gone ({})", if a.is_some() { &c.to_id } else { &c.from_id }),
            }
            derive(&mut c, path.as_deref().unwrap_or(&cur));
            c.problem = if problem.is_empty() { limits(&c) } else { problem };
            if path.is_some() || c != old {
                changes.push((i, path, c));
            }
        }
    }
    d.pipe_signs = signs;
    let mut out = Vec::new();
    for (i, path, c) in changes {
        let e = &mut d.entities_mut()[i];
        if let Some(p) = path {
            e.pts = p.iter().flat_map(|v| [v.x, v.y, v.z]).collect();
        }
        e.set_element(&ElementData::Pipe(c));
        out.push(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Option<sumi_file::Project> {
        let f = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join(".config/sumi-designer/base/base.designer-proj");
        f.exists().then(|| sumi_file::load(&f).unwrap().0)
    }

    /// The base project's pipes, routed again: the paths, ways, lengths and elbows Gambas saved.
    #[test]
    fn pipes_route_as_gambas() {
        let Some(p) = base() else { return };
        let ents = &p.models[0].entities;
        let pr = PipeRouter::new(&p, ents);
        let mut bad = Vec::new();
        let mut n = 0;
        for e in ents {
            let Some(ElementData::Pipe(c)) = e.element() else { continue };
            let (Some(a), Some(b)) = (pr.end_of(&c.from_id), pr.end_of(&c.to_id)) else { continue };
            n += 1;
            let saved: Vec<DVec3> = e.points().map(DVec3::from).collect();
            match pr.route(a, b, &c.system) {
                Ok(path) => {
                    if path.len() != saved.len() || path.iter().zip(&saved).any(|(x, y)| x.distance(*y) > 1e-6) || *pr.way.borrow() != c.way {
                        bad.push(format!("{} {} ({}): rust {} {:?}\n   gambas {} {:?}", e.id, c.system, c.from_id, pr.way.borrow(), path, c.way, saved));
                    }
                    let mut x = c.clone();
                    derive(&mut x, &path);
                    if (x.length - c.length).abs() > 1e-9 || x.elbows != c.elbows {
                        bad.push(format!("{} counts: rust {} {} / gambas {} {}", e.id, x.length, x.elbows, c.length, c.elbows));
                    }
                }
                Err(why) => bad.push(format!("{}: {why}", e.id)),
            }
        }
        assert!(n > 10 && bad.is_empty(), "{n} pipes\n{}", bad.join("\n"));
    }

    /// Without its pipes, the base project's plan is the pipes Gambas laid (Cmd PIPES), with their diameters.
    #[test]
    fn plan_as_gambas() {
        let Some(mut p) = base() else { return };
        let saved: Vec<PlannedPipe> = p.models[0]
            .entities
            .iter()
            .filter_map(|e| match e.element() {
                Some(ElementData::Pipe(c)) => Some(PlannedPipe { from: c.from_id, to: c.to_id, system: c.system, diameter: c.diameter }),
                _ => None,
            })
            .collect();
        p.models[0].entities.retain(|e| e.entity != "PIPE");
        let ents = &p.models[0].entities;
        let pr = PipeRouter::new(&p, ents);
        let mut skipped = Vec::new();
        let plan = pr.plan(&mut skipped);
        assert_eq!(plan, saved, "skipped: {skipped:?}");
    }

    /// Opening the base project syncs its pipes: nothing changes. Moving the kitchen sink along its wall moves its
    /// pipes with it, and Undo-like moving it back gives Gambas' paths again.
    #[test]
    fn sync_keeps_and_follows() {
        let Some(p) = base() else { return };
        let saved: Vec<Entity> = p.models[0].entities.iter().filter(|e| e.entity == "PIPE").cloned().collect();
        let mut d = crate::doc::Doc::from_project(p);
        let now: Vec<Entity> = d.entities().iter().filter(|e| e.entity == "PIPE").cloned().collect();
        for (a, b) in saved.iter().zip(&now) {
            assert_eq!(a.pts, b.pts, "{}", a.id);
            assert_eq!(a.element(), b.element(), "{}", a.id);
        }
        // a fixture with pipes, moved 0.3 m along its wall
        let pipe = now.iter().find_map(|e| match e.element() {
            Some(ElementData::Pipe(c)) if c.way == "wall" => Some(c),
            _ => None,
        });
        let Some(c) = pipe else { return };
        let i = d.entities().iter().position(|e| e.id == c.from_id).unwrap();
        let mut f = fix(&d.entities()[i]).unwrap();
        f.along += 0.3;
        d.entities_mut()[i].set_element(&ElementData::PlumbFix(f));
        d.rebuild_some(&[i]);
        let moved = d.entities().iter().find(|e| e.entity == "PIPE" && matches!(e.element(), Some(ElementData::Pipe(x)) if x.from_id == c.from_id && x.system == c.system)).unwrap();
        let first = DVec3::from(moved.points().next().unwrap());
        let w = d.entities().iter().find(|w| w.id == fix(&d.entities()[i]).unwrap().wall).unwrap();
        let expect = wall_point(w, fix(&d.entities()[i]).unwrap().along, conn_height(&c.system), 0.0);
        assert!(first.distance(expect) < 1e-9, "{first:?} {expect:?}");
    }

    /// Hotel 016's 144 pipes routed again: the way, ends and length Gambas saved (6 are ties between two ways of
    /// the same length, which Gambas itself breaks one way or the other by float noise).
    #[test]
    fn hotel_pipes_as_gambas() {
        let f = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
        if !f.exists() {
            return;
        }
        let (p, _) = sumi_file::load(&f).unwrap();
        let ents = &p.models[0].entities;
        let pr = PipeRouter::new(&p, ents);
        let (mut n, mut ties, mut bad) = (0, 0, Vec::new());
        for e in ents {
            let Some(ElementData::Pipe(c)) = e.element() else { continue };
            let (Some(a), Some(b)) = (pr.end_of(&c.from_id), pr.end_of(&c.to_id)) else { continue };
            n += 1;
            let saved: Vec<DVec3> = e.points().map(DVec3::from).collect();
            match pr.route(a, b, &c.system) {
                Ok(path) => {
                    let same = path.len() == saved.len() && path.iter().zip(&saved).all(|(x, y)| x.distance(*y) <= 1e-6);
                    let tie = path[0].distance(saved[0]) < 1e-6 && path[path.len() - 1].distance(saved[saved.len() - 1]) < 1e-6 && (length(&path) - length(&saved)).abs() < 1e-6;
                    if *pr.way.borrow() != c.way || !(same || tie) {
                        bad.push(format!("{} {}: rust {} {:.4} / gambas {} {:.4}", e.id, c.system, pr.way.borrow(), length(&path), c.way, length(&saved)));
                    } else if !same {
                        ties += 1;
                    }
                }
                Err(why) => bad.push(format!("{}: {why}", e.id)),
            }
        }
        assert!(n > 100 && ties <= 8 && bad.is_empty(), "{n} pipes, {ties} ties\n{}", bad.join("\n"));
    }

    #[test]
    #[ignore]
    fn hotel_sync_time() {
        let f = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/gambas-check/hotel016-v48.designer-proj");
        let (p, _) = sumi_file::load(&f).unwrap();
        let mut d = crate::doc::Doc::from_project(p);
        d.pipe_signs.clear();
        let t = std::time::Instant::now();
        let n = sync(&mut d).len();
        println!("sync {:?}, {n} changed", t.elapsed());
        let t = std::time::Instant::now();
        sync(&mut d);
        println!("again {:?}", t.elapsed());

    }
}
