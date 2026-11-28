//! Load generation: ports of `e3d.GenerarPesoPropio` (self-weight) and
//! `e3d.GenerarSobrecargas` (slab dead + live load onto the grillage bars).
//!
//! Both Gambas routines first clear the target load states completely
//! (`BorrarEstado`), user loads included; we do the same and report how many
//! loads were removed so the user interface can warn before doing it.
//!
//! Gambas behaviour kept in compat mode, corrected in fixed mode:
//! * G1 `GenerarSobrecargas` gives every slab bar a tributary width of
//!   0.5 x its own length ("because the grid is square"). That is right only
//!   for interior bars of a square grid: edge bars carry half of that, and in
//!   a rectangular grid the width of a bar is half the spacing of the *other*
//!   direction. The total therefore exceeds g x area by about (n+1)/n.
//!   Fixed: every grid cell gives a quarter of its area to each of its four
//!   bars, so the total is exactly g x area for any grid.
//! * G2 a slab bar belongs to a slab when `grupo` = slab handle. Older files
//!   give every grid bar `grupo` 1, so nothing is loaded (and
//!   `GenerarPesoPropio` stops with a Null object error looking the slab up).
//!   Fixed: if no bar matches the handle, membership is geometric (a slab
//!   bar with both ends in the slab plane and inside its outline).

use crate::materials::MaterialLibrary;
use crate::model::*;
use crate::units::UnitFactors;
use e3d_i18n::{t as tr, tf};
use std::collections::{HashMap, HashSet};

/// `tipo_losa`
pub const KIND_SLAB: i32 = 3;
/// Global uniform load along the whole bar (`tipo` 22).
pub const LOAD_GLOBAL_UNIFORM: i32 = 22;

/// Load states Gambas uses for generated loads (`flags`).
pub const STATE_SELF_WEIGHT: i32 = 1;
pub const STATE_DEAD: i32 = 2;
pub const STATE_LIVE: i32 = 3;

/// What a generation step did, for the user to check.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenReport {
    pub state: i32,
    /// Loads (node + bar) deleted from the state before generating.
    pub removed: usize,
    /// Bar loads added.
    pub added: usize,
    /// Total vertical load generated (sum of q x L), positive downwards.
    pub total: f64,
    /// What the total should be (g x area summed over the slabs), when known.
    pub expected: Option<f64>,
    pub warnings: Vec<String>,
}

impl Model {
    /// End coordinates of every bar (None when a node is missing).
    pub fn bar_ends_xyz(&self) -> Vec<Option<([f64; 3], [f64; 3])>> {
        let idx: HashMap<&str, [f64; 3]> = self.nodes.iter().map(|n| (n.handle.as_str(), [n.x, n.y, n.z])).collect();
        self.bars.iter().map(|b| Some((*idx.get(b.ni.as_str())?, *idx.get(b.nf.as_str())?))).collect()
    }

    fn bar_lengths(ends: &[Option<([f64; 3], [f64; 3])>]) -> Vec<f64> {
        ends.iter()
            .map(|e| e.map_or(0.0, |(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()))
            .collect()
    }

    /// Number of node and bar loads in a state.
    pub fn loads_in_state(&self, state: i32) -> usize {
        self.nodes.iter().map(|n| n.loads.iter().filter(|c| c.state == state).count()).sum::<usize>()
            + self.bars.iter().map(|b| b.loads.iter().filter(|c| c.state == state).count()).sum::<usize>()
    }

    /// `e3d.BorrarEstado`: removes every node and bar load of a state.
    pub fn clear_state(&mut self, state: i32) -> usize {
        let before = self.loads_in_state(state);
        for n in &mut self.nodes {
            n.loads.retain(|c| c.state != state);
        }
        for b in &mut self.bars {
            b.loads.retain(|c| c.state != state);
        }
        before
    }

    /// Area of a slab from its corner nodes (p1-p2 and p1-p3 are sides, p4
    /// is opposite p1), as two triangles.
    pub fn slab_area(&self, slab: &Slab) -> Option<f64> {
        let p = |k: usize| self.node(&slab.nodes[k]).map(|n| [n.x, n.y, n.z]);
        let (c1, c2, c3, c4) = (p(0)?, p(1)?, p(2)?, p(3)?);
        Some(tri_area(c1, c2, c4) + tri_area(c1, c4, c3))
    }

    /// Bars of each slab (indices into `bars`), in `slabs` order.
    ///
    /// `by_handle_only` reproduces Gambas (`grupo` = slab handle). Otherwise a
    /// slab with no bar matching its handle falls back to geometric
    /// membership (G2).
    pub fn slab_members(&self, by_handle_only: bool) -> Vec<Vec<usize>> {
        let xyz: Vec<[f64; 3]> = self.nodes.iter().map(|n| [n.x, n.y, n.z]).collect();
        let idx: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let ends: Vec<Option<(usize, usize)>> =
            self.bars.iter().map(|b| Some((*idx.get(b.ni.as_str())?, *idx.get(b.nf.as_str())?))).collect();
        self.slabs
            .iter()
            .map(|s| {
                let by_handle: Vec<usize> = (0..self.bars.len())
                    .filter(|&i| self.bars[i].kind == KIND_SLAB && self.bars[i].group == s.handle)
                    .collect();
                if !by_handle.is_empty() || by_handle_only {
                    return by_handle;
                }
                let corner = |k: usize| idx.get(s.nodes[k].as_str()).map(|&i| xyz[i]);
                let (Some(c1), Some(c2), Some(c3)) = (corner(0), corner(1), corner(2)) else { return Vec::new() };
                let inside = Outline::new(c1, c2, c3, corner(3));
                let Some(inside) = inside else { return Vec::new() };
                (0..self.bars.len())
                    .filter(|&i| {
                        self.bars[i].kind == KIND_SLAB
                            && ends[i].is_some_and(|(a, b)| inside.contains(xyz[a]) && inside.contains(xyz[b]))
                    })
                    .collect()
            })
            .collect()
    }

    /// `GenerarPesoPropio(state)`: a global uniform load area x density on
    /// every bar (x `alivianado` for slab bars), after clearing the state.
    ///
    /// `alivianado` is the *average* factor of the whole slab, applied evenly
    /// to its grid: the slab's total weight reaching beams and columns is
    /// right, though a real lightened slab is solid along the perimeter (beam
    /// compression flange) and lighter in the middle, so the self-weight
    /// moments inside the slab are slightly overestimated.
    pub fn generate_self_weight(&mut self, lib: &MaterialLibrary, f: &UnitFactors, state: i32, compat: bool) -> GenReport {
        let mut rep = GenReport { state, ..Default::default() };
        // lightening per bar
        let members = self.slab_members(compat);
        // lightening: unknown or meaningless values count as solid, it is
        // safer to overestimate the weight (fixed mode; Gambas uses the
        // value as read, 0 included)
        let mut light: HashMap<usize, f64> = HashMap::new();
        for (si, (s, bars)) in self.slabs.iter().zip(&members).enumerate() {
            let mut f = s.lightening;
            if !compat && !(f > 0.0 && f <= 1.0) {
                let name = if s.name.trim().is_empty() { format!("#{}", si + 1) } else { s.name.clone() };
                rep.warnings.push(tf("slab {0}: lightening {1} is not between 0 and 1, taken as solid (1)", &[&name, &f]));
                f = 1.0;
            }
            for &b in bars {
                light.insert(b, f);
            }
        }
        let orphans = (0..self.bars.len()).filter(|i| self.bars[*i].kind == KIND_SLAB && !light.contains_key(i)).count();
        if orphans > 0 {
            let mut msg = tf("{0} slab bars belong to no slab: their weight is not lightened", &[&orphans]);
            if compat {
                msg += tr(" (Gambas stops here with a Null object error)");
            }
            rep.warnings.push(msg);
        }
        rep.removed = self.clear_state(state);
        let lens = Self::bar_lengths(&self.bar_ends_xyz());
        let mut no_section = 0;
        for i in 0..self.bars.len() {
            let b = &self.bars[i];
            let Some(sec) = self.section(b.section) else {
                no_section += 1;
                continue;
            };
            let mut q = sec.area * lib.resolve(&b.material).density * f.factor_den;
            if let Some(l) = light.get(&i) {
                q *= l;
            }
            rep.total += q * lens[i];
            rep.added += 1;
            self.bars[i].loads.push(BarLoad { kind: LOAD_GLOBAL_UNIFORM, py: -q, state, ..Default::default() });
        }
        if no_section > 0 {
            rep.warnings.push(tf("{0} bars have no section and got no self-weight", &[&no_section]));
        }
        self.refresh_totals();
        rep
    }

    /// `GenerarSobrecargas`: slab dead load `g` into `dead_state` and live
    /// load `p` into `live_state`, as global uniform loads on the slab bars,
    /// after clearing both states. See G1 for the tributary widths.
    pub fn generate_slab_loads(&mut self, dead_state: i32, live_state: i32, compat: bool) -> [GenReport; 2] {
        let mut reps = [
            GenReport { state: dead_state, ..Default::default() },
            GenReport { state: live_state, ..Default::default() },
        ];
        let members = self.slab_members(compat);
        let ends = self.bar_ends_xyz();
        let lens = Self::bar_lengths(&ends);
        reps[0].removed = self.clear_state(dead_state);
        reps[1].removed = if live_state != dead_state { self.clear_state(live_state) } else { 0 };
        let mut expected = [0.0, 0.0];
        let mut unknown_area = false;
        for (si, bars) in members.iter().enumerate() {
            let (g, p) = (self.slabs[si].g, self.slabs[si].p);
            let area = self.slab_area(&self.slabs[si]);
            match area {
                Some(a) => {
                    expected[0] += g * a;
                    expected[1] += p * a;
                }
                None => unknown_area = true,
            }
            if bars.is_empty() && (g != 0.0 || p != 0.0) {
                let name = if self.slabs[si].name.trim().is_empty() { format!("#{}", si + 1) } else { self.slabs[si].name.clone() };
                for r in &mut reps {
                    r.warnings.push(tf("slab {0} has no bars: its loads were not generated", &[&name]));
                }
                continue;
            }
            // load per unit length = q x width
            let name = if self.slabs[si].name.trim().is_empty() { format!("#{}", si + 1) } else { self.slabs[si].name.clone() };
            let loaded: Vec<(usize, f64)> = if compat {
                bars.iter().map(|&b| (b, 0.5 * lens[b])).collect()
            } else {
                // cells are closed by any bar in the slab plane (the edge
                // beams too, which then take the share of their side)
                let frame = self.bars_in_slab(si, bars, &ends);
                let w = self.tributary_widths(&frame, self.slab_normal(si));
                let lost = frame.iter().zip(&w).take(bars.len()).filter(|(_, w)| **w == 0.0).count();
                if lost > 0 && (g != 0.0 || p != 0.0) {
                    for r in &mut reps {
                        r.warnings.push(tf("slab {0}: {1} bars are not the side of any grid cell and got no load", &[&name, &lost]));
                    }
                }
                frame.into_iter().zip(w).filter(|(_, w)| *w > 0.0).collect()
            };
            // per slab check: loaded area = slab area
            if let Some(a) = area.filter(|a| *a > 0.0 && (g != 0.0 || p != 0.0)) {
                let got: f64 = loaded.iter().map(|(b, w)| w * lens[*b]).sum();
                if (got - a).abs() > 0.005 * a {
                    let name = if self.slabs[si].name.trim().is_empty() { format!("#{}", si + 1) } else { self.slabs[si].name.clone() };
                    for r in &mut reps {
                        r.warnings.push(tf(
                            "slab {0}: the grid carries {1} of {2} area ({3}%): check how its bars connect",
                            &[&name, &format!("{got:.3}"), &format!("{a:.3}"), &format!("{:+.1}", 100.0 * (got - a) / a)],
                        ));
                    }
                }
            }
            for (b, w) in loaded {
                let len = lens[b];
                for (k, (q, state)) in [(g, dead_state), (p, live_state)].into_iter().enumerate() {
                    // Gambas adds the load even when q = 0
                    if q == 0.0 && !compat {
                        continue;
                    }
                    self.bars[b].loads.push(BarLoad { kind: LOAD_GLOBAL_UNIFORM, py: -q * w, state, ..Default::default() });
                    reps[k].added += 1;
                    reps[k].total += q * w * len;
                }
            }
        }
        reps[0].expected = Some(expected[0]);
        reps[1].expected = Some(expected[1]);
        if unknown_area {
            for r in &mut reps {
                r.warnings.push(tr("some slabs have missing corner nodes: their area is not in g x area").into());
            }
        }
        self.refresh_totals();
        reps
    }

    /// Normal of a slab from its corners (vertical if they are missing).
    pub fn slab_normal(&self, slab: usize) -> [f64; 3] {
        let s = &self.slabs[slab];
        let p = |k: usize| self.node(&s.nodes[k]).map(|n| [n.x, n.y, n.z]);
        match (p(0), p(1), p(2)) {
            (Some(a), Some(b), Some(c)) => cross([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]),
            _ => [0.0, 1.0, 0.0],
        }
    }

    /// The slab's bars plus every other bar lying in its plane inside its
    /// outline (edge and interior beams).
    pub fn bars_in_slab(&self, slab: usize, members: &[usize], ends: &[Option<([f64; 3], [f64; 3])>]) -> Vec<usize> {
        let s = &self.slabs[slab];
        let corner = |k: usize| self.node(&s.nodes[k]).map(|n| [n.x, n.y, n.z]);
        let mut out = members.to_vec();
        if let (Some(c1), Some(c2), Some(c3)) = (corner(0), corner(1), corner(2)) {
            if let Some(o) = Outline::new(c1, c2, c3, corner(3)) {
                let set: HashSet<usize> = members.iter().copied().collect();
                for (i, e) in ends.iter().enumerate() {
                    if !set.contains(&i) && e.is_some_and(|(a, c)| o.contains(a) && o.contains(c)) {
                        out.push(i);
                    }
                }
            }
        }
        out
    }

    /// Tributary width of each bar of a grillage lying in a plane with the
    /// given normal. The bars split the plane into cells (the bounded faces
    /// of the planar graph, found by walking half-edges, so cells with
    /// T-junctions where grids of different spacing meet are handled). Every
    /// cell gives an equal share of its area to each straight side (a quarter
    /// for a quadrilateral), shared among the bars of that side by length;
    /// width = area received / length. Bars that bound no cell get 0.
    pub fn tributary_widths(&self, bars: &[usize], normal: [f64; 3]) -> Vec<f64> {
        let idx: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let xyz = |i: usize| [self.nodes[i].x, self.nodes[i].y, self.nodes[i].z];
        let (e1, e2) = plane_basis(normal);
        let p2 = |i: usize| { let p = xyz(i); (dot(p, e1), dot(p, e2)) };
        // undirected edges, deduplicated; edge -> positions in `bars`
        // (duplicated bars share their side equally)
        let mut edge: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (k, &b) in bars.iter().enumerate() {
            let bar = &self.bars[b];
            let (Some(&i), Some(&j)) = (idx.get(bar.ni.as_str()), idx.get(bar.nf.as_str())) else { continue };
            if i != j {
                edge.entry((i.min(j), i.max(j))).or_default().push(k);
            }
        }
        let mut area = vec![0.0; bars.len()];
        for face in self.planar_faces(bars, normal) {
            let pts: Vec<(f64, f64)> = face.iter().map(|&v| p2(v)).collect();
            let m = pts.len();
            let sa: f64 = (0..m).map(|k| { let (p, q) = (pts[k], pts[(k + 1) % m]); p.0 * q.1 - q.0 * p.1 }).sum::<f64>() / 2.0;
            // straight sides: break where the direction turns
            let dir = |k: usize| { let (p, q) = (pts[k], pts[(k + 1) % m]); (q.1 - p.1).atan2(q.0 - p.0) };
            let turns = |k: usize| {
                let mut d = (dir(k) - dir((k + m - 1) % m)).abs();
                if d > std::f64::consts::PI { d = 2.0 * std::f64::consts::PI - d; }
                d > 1e-6
            };
            let Some(first) = (0..m).find(|&k| turns(k)) else { continue };
            let mut sides: Vec<Vec<usize>> = Vec::new(); // segment start indices
            for s in 0..m {
                let k = (first + s) % m;
                if turns(k) { sides.push(Vec::new()); }
                sides.last_mut().unwrap().push(k);
            }
            let share = sa / sides.len() as f64;
            let seglen = |k: usize| { let (p, q) = (pts[k], pts[(k + 1) % m]); ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt() };
            for side in &sides {
                let total: f64 = side.iter().map(|&k| seglen(k)).sum();
                for &k in side {
                    let (u, v) = (face[k], face[(k + 1) % m]);
                    if let Some(dups) = edge.get(&(u.min(v), u.max(v))) {
                        for &e in dups {
                            area[e] += share * seglen(k) / total / dups.len() as f64;
                        }
                    }
                }
            }
        }
        bars.iter()
            .zip(area)
            .map(|(&b, a)| {
                let (p, q) = (self.bars[b].ni.as_str(), self.bars[b].nf.as_str());
                match (idx.get(p), idx.get(q)) {
                    (Some(&i), Some(&j)) => {
                        let l = dist(xyz(i), xyz(j));
                        if l > 0.0 { a / l } else { 0.0 }
                    }
                    _ => 0.0,
                }
            })
            .collect()
    }

    /// The cells the bars make in a plane: bounded faces of the planar
    /// graph (node indices), counter-clockwise seen from `normal`, found by
    /// walking half-edges; a cell with a T-junction keeps its middle node.
    pub fn planar_faces(&self, bars: &[usize], normal: [f64; 3]) -> Vec<Vec<usize>> {
        let idx: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let xyz = |i: usize| [self.nodes[i].x, self.nodes[i].y, self.nodes[i].z];
        let (e1, e2) = plane_basis(normal);
        let p2 = |i: usize| { let p = xyz(i); (dot(p, e1), dot(p, e2)) };
        let mut edges: HashSet<(usize, usize)> = HashSet::new();
        for &b in bars {
            let bar = &self.bars[b];
            let (Some(&i), Some(&j)) = (idx.get(bar.ni.as_str()), idx.get(bar.nf.as_str())) else { continue };
            if i != j {
                edges.insert((i.min(j), i.max(j)));
            }
        }
        // outgoing half-edges sorted by angle
        let mut out: HashMap<usize, Vec<(f64, usize)>> = HashMap::new();
        for &(i, j) in &edges {
            for (a, b) in [(i, j), (j, i)] {
                let ((xa, ya), (xb, yb)) = (p2(a), p2(b));
                out.entry(a).or_default().push(((yb - ya).atan2(xb - xa), b));
            }
        }
        for v in out.values_mut() {
            v.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        // next half-edge after (a -> b): at b, the outgoing edge just before
        // (clockwise from) b -> a; this walks each face counter-clockwise
        let next = |a: usize, b: usize| -> usize {
            let v = &out[&b];
            let back = v.iter().position(|&(_, c)| c == a).unwrap();
            v[(back + v.len() - 1) % v.len()].1
        };
        let mut used: HashSet<(usize, usize)> = HashSet::new();
        let mut keys: Vec<(usize, usize)> = edges.iter().copied().collect();
        keys.sort_unstable();
        let mut faces = Vec::new();
        for &(i, j) in &keys {
            for start in [(i, j), (j, i)] {
                if used.contains(&start) {
                    continue;
                }
                let mut face = vec![start.0];
                let (mut a, mut b) = start;
                used.insert(start);
                let mut ok = true;
                loop {
                    let c = next(a, b);
                    (a, b) = (b, c);
                    if (a, b) == start {
                        break;
                    }
                    face.push(a);
                    if !used.insert((a, b)) || face.len() > edges.len() * 2 {
                        ok = false;
                        break;
                    }
                }
                if !ok || face.len() < 3 {
                    continue;
                }
                // signed area (shoelace): > 0 bounded face, < 0 outer face
                let pts: Vec<(f64, f64)> = face.iter().map(|&v| p2(v)).collect();
                let m = pts.len();
                let sa: f64 = (0..m).map(|k| { let (p, q) = (pts[k], pts[(k + 1) % m]); p.0 * q.1 - q.0 * p.1 }).sum::<f64>() / 2.0;
                if sa > 1e-12 {
                    faces.push(face);
                }
            }
        }
        faces
    }
}

/// Orthonormal e1, e2 of a plane, with e1 × e2 along `normal`.
fn plane_basis(normal: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let nl = dot(normal, normal).sqrt();
    let n = if nl > 0.0 { normal.map(|c| c / nl) } else { [0.0, 1.0, 0.0] };
    let t = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let e1 = { let c = cross(n, t); let l = dot(c, c).sqrt(); c.map(|x| x / l) };
    (e1, cross(n, e1))
}

fn tri_area(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / 2.0
}

/// Parallelogram c1 + a u + b w, 0 <= a, b <= 1, with a thickness tolerance.
struct Outline {
    c1: [f64; 3],
    u: [f64; 3],
    w: [f64; 3],
    nrm: [f64; 3],
    nlen: f64,
    uu: f64,
    uw: f64,
    ww: f64,
    det: f64,
    tol: f64,
    /// The fourth corner in (u, w) coordinates; None: a parallelogram.
    c4: Option<(f64, f64)>,
}

/// Distance between two points.
fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
}

fn cross(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Outline {
    /// The slab outline from its corners in file order: c1, c2 along one
    /// side, c3 along the other from c1, c4 opposite c1 (a quadrilateral;
    /// without c4 the parallelogram c1 c2 c3).
    fn new(c1: [f64; 3], c2: [f64; 3], c3: [f64; 3], c4: Option<[f64; 3]>) -> Option<Outline> {
        let u = [c2[0] - c1[0], c2[1] - c1[1], c2[2] - c1[2]];
        let w = [c3[0] - c1[0], c3[1] - c1[1], c3[2] - c1[2]];
        let (uu, uw, ww) = (dot(u, u), dot(u, w), dot(w, w));
        let det = uu * ww - uw * uw;
        if det.abs() < 1e-12 {
            return None;
        }
        let nrm = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let nlen = dot(nrm, nrm).sqrt();
        let mut o = Outline { c1, u, w, nrm, nlen, uu, uw, ww, det, tol: 1e-3 * uu.sqrt().max(ww.sqrt()), c4: None };
        if let Some(c4) = c4 {
            let (a, b) = o.coords(c4);
            // a convex quadrilateral c1 c2 c4 c3, else the parallelogram
            if a > 0.0 && b > 0.0 && a + b > 1.0 && (a - 1.0).abs() + (b - 1.0).abs() > 1e-9 {
                o.c4 = Some((a, b));
            }
        }
        Some(o)
    }

    fn coords(&self, p: [f64; 3]) -> (f64, f64) {
        let q = [p[0] - self.c1[0], p[1] - self.c1[1], p[2] - self.c1[2]];
        let (qu, qw) = (dot(q, self.u), dot(q, self.w));
        ((self.ww * qu - self.uw * qw) / self.det, (self.uu * qw - self.uw * qu) / self.det)
    }

    fn contains(&self, p: [f64; 3]) -> bool {
        let q = [p[0] - self.c1[0], p[1] - self.c1[1], p[2] - self.c1[2]];
        if (dot(q, self.nrm) / self.nlen).abs() > self.tol {
            return false;
        }
        let (a, b) = self.coords(p);
        let e = 1e-6;
        match self.c4 {
            None => (-e..=1.0 + e).contains(&a) && (-e..=1.0 + e).contains(&b),
            Some(c4) => {
                // counter-clockwise in (a, b): c1 (0,0), c2 (1,0), c4, c3 (0,1)
                let poly = [(0.0, 0.0), (1.0, 0.0), c4, (0.0, 1.0)];
                (0..4).all(|k| {
                    let (p0, p1) = (poly[k], poly[(k + 1) % 4]);
                    let l = (p1.0 - p0.0).hypot(p1.1 - p0.1);
                    (p1.0 - p0.0) * (b - p0.1) - (p1.1 - p0.1) * (a - p0.0) >= -e * l
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::SlabSpec;

    fn slab_model(lx: f64, lz: f64, s: f64) -> Model {
        let mut m = Model::default();
        m.add_slab(&SlabSpec {
            corners: [[0.0, 3.0, 0.0], [lx, 3.0, 0.0], [lx, 3.0, lz], [0.0, 3.0, lz]],
            spacing: s,
            thickness: 0.12,
            material: "Unitario".into(),
            lightening: 0.5,
            g: 150.0,
            g_state: 2,
            p: 200.0,
            p_state: 3,
        });
        m
    }

    #[test]
    fn slab_loads_total_g_times_area() {
        for (lx, lz, s) in [(4.0, 4.0, 0.5), (6.0, 4.0, 0.5), (5.0, 3.0, 0.7)] {
            let mut m = slab_model(lx, lz, s);
            let area = lx * lz;
            let [d, l] = m.generate_slab_loads(2, 3, false);
            assert!(d.removed > 0, "add_slab loads are replaced");
            assert!((d.total - 150.0 * area).abs() < 1e-9 * area, "{} vs {}", d.total, 150.0 * area);
            assert!((l.total - 200.0 * area).abs() < 1e-9 * area);
            assert_eq!(d.expected.map(|e| (e - 150.0 * area).abs() < 1e-9), Some(true));
            assert!(d.warnings.is_empty(), "{:?}", d.warnings);
        }
    }

    #[test]
    fn same_as_add_slab_widths() {
        // add_slab already uses exact tributary widths: regenerating gives the same loads
        let m0 = slab_model(6.0, 4.0, 0.5);
        let mut m = m0.clone();
        m.generate_slab_loads(2, 3, false);
        for (a, b) in m0.bars.iter().zip(&m.bars) {
            assert_eq!(a.loads.len(), b.loads.len());
            for (x, y) in a.loads.iter().zip(&b.loads) {
                assert!((x.py - y.py).abs() < 1e-9, "{x:?} {y:?}");
            }
        }
    }

    #[test]
    fn edge_beams_close_the_cells() {
        // the slab border is beams (kind 1), as in estru3D plans
        let mut m = slab_model(6.0, 4.0, 0.5);
        for b in &mut m.bars {
            if (b.axis == 1 && (b.pos_z == 0 || b.pos_z == 8)) || (b.axis == 2 && (b.pos_x == 0 || b.pos_x == 12)) {
                b.kind = 1;
            }
        }
        let [d, _] = m.generate_slab_loads(2, 3, false);
        assert!(d.warnings.is_empty(), "{:?}", d.warnings);
        assert!((d.total - 150.0 * 24.0).abs() < 1e-9, "{}", d.total);
        // lightening 0 counts as solid in fixed mode
        m.slabs[0].lightening = 0.0;
        let lib = MaterialLibrary::builtin();
        let f = UnitFactors::from_units(&m.units);
        let fixed = m.clone().generate_self_weight(&lib, &f, 1, false);
        assert_eq!(fixed.warnings.len(), 1);
        m.slabs[0].lightening = 1.0;
        let solid = m.clone().generate_self_weight(&lib, &f, 1, false);
        assert!((fixed.total - solid.total).abs() < 1e-9);
        let mm = &m;
        let beam_load: f64 = mm.bars.iter().filter(|b| b.kind == 1).flat_map(|b| b.loads.iter().filter(|c| c.state == 2).map(move |c| -c.py * mm.bar_length(b).unwrap())).sum();
        assert!((beam_load - 150.0 * 0.125 * 20.0).abs() < 1e-9, "{beam_load}");
    }

    #[test]
    fn neighbours_with_different_grids() {
        let mut m = slab_model(4.0, 4.0, 1.0);
        m.add_slab(&SlabSpec {
            corners: [[4.0, 3.0, 0.0], [7.0, 3.0, 0.0], [7.0, 3.0, 4.0], [4.0, 3.0, 4.0]],
            spacing: 0.75,
            thickness: 0.12,
            material: "Unitario".into(),
            lightening: 1.0,
            g: 300.0,
            g_state: 2,
            p: 0.0,
            p_state: 3,
        });
        // add_slab already loads exactly
        let mm = &m;
        let before: f64 = -mm.bars.iter().flat_map(|b| b.loads.iter().filter(|c| c.state == 2).map(move |c| c.py * mm.bar_length(b).unwrap())).sum::<f64>();
        assert!((before - 6000.0).abs() < 1e-9, "{before}");
        let [d, _] = m.generate_slab_loads(2, 3, false);
        assert!(d.warnings.is_empty(), "{:?}", d.warnings);
        let exact = 150.0 * 16.0 + 300.0 * 12.0;
        assert!((d.total - exact).abs() < 1e-9 * exact, "{} vs {exact}", d.total);
    }

    #[test]
    fn gambas_overloads_edges() {
        // square 4x4 m grid of 0.5 m: n = 8 cells per side, Gambas total = g area (n+1)/n
        let mut m = slab_model(4.0, 4.0, 0.5);
        let [d, _] = m.generate_slab_loads(2, 3, true);
        let exact = 150.0 * 16.0;
        assert!((d.total - exact * 9.0 / 8.0).abs() < 1e-9, "{}", d.total);
    }

    #[test]
    fn geometric_membership_for_old_files() {
        let mut m = slab_model(4.0, 4.0, 1.0);
        for b in &mut m.bars {
            b.group = "1".into();
        }
        assert!(m.slab_members(true)[0].is_empty());
        assert_eq!(m.slab_members(false)[0].len(), m.bars.len());
    }

    #[test]
    fn self_weight() {
        let mut m = slab_model(4.0, 4.0, 1.0);
        let lib = MaterialLibrary::builtin();
        let f = UnitFactors::from_units(&m.units);
        let rep = m.generate_self_weight(&lib, &f, 1, false);
        assert_eq!(rep.added, m.bars.len());
        // sections are (spacing/2 x d): interior bars carry s/2 x d, edges too (grillage model)
        let rho = lib.resolve("Unitario").density * f.factor_den;
        let expected: f64 = m.bars.iter().map(|b| m.section(b.section).unwrap().area * m.bar_length(b).unwrap()).sum::<f64>() * rho * 0.5;
        assert!((rep.total - expected).abs() < 1e-9 * expected);
        assert_eq!(m.loads_in_state(1), m.bars.len());
        // running it again replaces, does not add
        let rep2 = m.generate_self_weight(&lib, &f, 1, false);
        assert_eq!(rep2.removed, m.bars.len());
        assert_eq!(m.loads_in_state(1), m.bars.len());
    }
}
