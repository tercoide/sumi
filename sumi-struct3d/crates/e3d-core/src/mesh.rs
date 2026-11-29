//! Own quadrilateral mesh for slabs as finite elements (not in Gambas).
//!
//! The grillage nodes can only give quads where the slab's grid is regular;
//! where grids of different spacing meet they leave cells of 5 or more
//! nodes, which needed triangles (stiff, poor moments). Here every floor of
//! horizontal slabs whose sides run along X and Z is meshed with one set of
//! grid lines shared by all its slabs:
//! * lines through the slab corners and through the nodes of the beams,
//!   columns and walls lying on the floor ("hard" lines, never moved);
//! * the lines of the existing grillages ("soft"), dropped when closer than
//!   `merge` x the local spacing to another line.
//!
//! Each slab gets the lines crossing it, so neighbouring slabs share their
//! edge nodes and every element is a rectangle. Beams on the floor are split
//! at the new nodes; grillage nodes left without elements are removed. The
//! loads of the removed slab bars go to the plate under each load
//! (bilinear weights), so every state keeps its total.
//!
//! The other slabs (a skewed side, inclined flights, vertical or rotated
//! ones) are meshed one by one in their own plane ([`Model::mesh_general`]):
//! rows along a pair of parallel sides, columns through the neighbours'
//! mesh nodes, beams and the slab's own grillage, triangles only where a
//! row ends on a skewed side. Sides already meshed by a neighbour keep the
//! neighbour's nodes, so the mesh stays conforming. Only slabs that are not
//! planar or not convex keep the grillage-node conversion
//! ([`Model::slabs_to_plates`]).

use crate::fem::{bar_load_resultant, SlabFem};
use crate::loads::KIND_SLAB;
use crate::model::*;
use std::collections::{HashMap, HashSet};

const TOL: f64 = 5e-4;

/// New handles, not used by anything in the model.
struct Handles {
    counter: u64,
    used: HashSet<String>,
}

impl Handles {
    fn next(&mut self) -> String {
        loop {
            self.counter += 1;
            let h = format!("{:X}", self.counter);
            if self.used.insert(h.clone()) {
                return h;
            }
        }
    }
}

/// One floor: slabs at the same height, axis-aligned.
struct Floor {
    y: f64,
    slabs: Vec<usize>,
}

impl Model {
    /// Slabs as shell elements on their own rectangular mesh (see the
    /// module documentation). Returns one report per slab.
    pub fn mesh_slabs(&mut self) -> Vec<SlabFem> {
        let members = self.slab_members(false);
        let ends = self.bar_ends_xyz();
        let idx: HashMap<String, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.clone(), i)).collect();
        let xyz = |m: &Model, h: &str| idx.get(h).map(|&i| [m.nodes[i].x, m.nodes[i].y, m.nodes[i].z]);

        // rectangles: (x0, x1, z0, z1, y) of axis-aligned horizontal slabs
        let mut rect: Vec<Option<(f64, f64, f64, f64, f64)>> = Vec::new();
        for s in &self.slabs {
            let c: Option<Vec<[f64; 3]>> = s.nodes.iter().map(|h| xyz(self, h)).collect();
            rect.push(c.and_then(|c| {
                let ys = c.iter().map(|p| p[1]);
                let (ymin, ymax) = ys.clone().fold((f64::MAX, f64::MIN), |a, y| (a.0.min(y), a.1.max(y)));
                if ymax - ymin > TOL {
                    return None;
                }
                let (x0, x1) = c.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
                let (z0, z1) = c.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[2]), a.1.max(p[2])));
                // every corner on the bounding rectangle's corners
                let on = |p: &[f64; 3]| ((p[0] - x0).abs() < TOL || (p[0] - x1).abs() < TOL) && ((p[2] - z0).abs() < TOL || (p[2] - z1).abs() < TOL);
                (c.iter().all(on) && x1 - x0 > TOL && z1 - z0 > TOL).then_some((x0, x1, z0, z1, c[0][1]))
            }));
        }
        let mut floors: Vec<Floor> = Vec::new();
        for (si, r) in rect.iter().enumerate() {
            let Some(r) = r else { continue };
            if members[si].is_empty() {
                continue;
            }
            match floors.iter_mut().find(|f| (f.y - r.4).abs() < TOL) {
                Some(f) => f.slabs.push(si),
                None => floors.push(Floor { y: r.4, slabs: vec![si] }),
            }
        }

        let mut reports: Vec<SlabFem> = self
            .slabs
            .iter()
            .enumerate()
            .map(|(si, s)| SlabFem { slab: if s.name.trim().is_empty() { format!("#{}", si + 1) } else { s.name.clone() }, ..Default::default() })
            .collect();
        let mut hg = Handles { counter: 0, used: self.handles_in_use() };
        hg.counter = hg.used.len() as u64;
        let mut remove_bars: HashSet<usize> = HashSet::new();
        let mut pending_loads: Vec<(usize, [f64; 3], [f64; 3], i32)> = Vec::new(); // (slab, point, force, state)
        let mut plate_counter = self.plates.len();
        let mut floor_nodes: Vec<(f64, Vec<String>)> = Vec::new();
        // nodes moved onto mesh lines: count, largest move
        let mut snapped = (0usize, 0.0f64);

        for fl in &floors {
            let inside_any = |x: f64, z: f64| {
                fl.slabs.iter().any(|&si| {
                    let (x0, x1, z0, z1, _) = rect[si].unwrap();
                    x >= x0 - TOL && x <= x1 + TOL && z >= z0 - TOL && z <= z1 + TOL
                })
            };
            let slab_bar: HashSet<usize> = fl.slabs.iter().flat_map(|&si| members[si].iter().copied()).filter(|&b| self.bars[b].kind == KIND_SLAB).collect();
            // hard and soft coordinates
            let (mut hx, mut hz, mut sx, mut sz) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let (mut px, mut pz) = (Vec::new(), Vec::new()); // slab edges: they win a merge
            for &si in &fl.slabs {
                let (x0, x1, z0, z1, _) = rect[si].unwrap();
                px.extend([x0, x1]);
                pz.extend([z0, z1]);
            }
            for (i, e) in ends.iter().enumerate() {
                let Some((a, b)) = e else { continue };
                for p in [a, b] {
                    if (p[1] - fl.y).abs() < TOL && inside_any(p[0], p[2]) {
                        if slab_bar.contains(&i) {
                            sx.push(p[0]);
                            sz.push(p[2]);
                        } else {
                            hx.push(p[0]);
                            hz.push(p[2]);
                        }
                    }
                }
            }
            // snap distance: a tenth of the typical grillage spacing (median
            // over the slabs of each slab's own spacing)
            let mut spacings: Vec<f64> = Vec::new();
            for &si in &fl.slabs {
                let mut xs: Vec<f64> = Vec::new();
                let mut zs: Vec<f64> = Vec::new();
                for &b in &members[si] {
                    if let Some((a, c)) = ends[b] {
                        xs.extend([a[0], c[0]]);
                        zs.extend([a[2], c[2]]);
                    }
                }
                for v in [&mut xs, &mut zs] {
                    v.sort_by(f64::total_cmp);
                    v.dedup_by(|a, b| (*a - *b).abs() < TOL);
                    let mut g: Vec<f64> = v.windows(2).map(|p| p[1] - p[0]).collect();
                    g.sort_by(f64::total_cmp);
                    if !g.is_empty() {
                        spacings.push(g[g.len() / 2]);
                    }
                }
            }
            spacings.sort_by(f64::total_cmp);
            let snap = if spacings.is_empty() { 10.0 * TOL } else { (0.1 * spacings[spacings.len() / 2]).max(TOL) };
            let lx = merge_lines(px, hx, sx, snap);
            let lz = merge_lines(pz, hz, sz, snap);
            // nodes of the floor near a line move onto it (closer than `snap`)
            for n in &mut self.nodes {
                if (n.y - fl.y).abs() >= TOL || !inside_any(n.x, n.z) {
                    continue;
                }
                for (v, lines) in [(&mut n.x, &lx), (&mut n.z, &lz)] {
                    if let Some(&l) = lines.iter().min_by(|a, b| (*a - *v).abs().total_cmp(&(*b - *v).abs())) {
                        let d = (l - *v).abs();
                        if d > 1e-12 && d <= snap {
                            *v = l;
                            snapped.0 += 1;
                            snapped.1 = snapped.1.max(d);
                        }
                    }
                }
            }

            // nodes of the floor, reusing existing ones
            let mut at: HashMap<(i64, i64), String> = HashMap::new();
            let key = |x: f64, z: f64| ((x / TOL).round() as i64, (z / TOL).round() as i64);
            for n in &self.nodes {
                if (n.y - fl.y).abs() < TOL {
                    at.entry(key(n.x, n.z)).or_insert_with(|| n.handle.clone());
                }
            }
            let mut created = Vec::new();
            for &si in &fl.slabs {
                let (x0, x1, z0, z1, _) = rect[si].unwrap();
                // the slab's edges are (or were snapped to) the nearest lines
                let near = |l: &[f64], v: f64| l.iter().copied().min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(v);
                let (x0, x1, z0, z1) = (near(&lx, x0), near(&lx, x1), near(&lz, z0), near(&lz, z1));
                let xs: Vec<f64> = lx.iter().copied().filter(|&x| x >= x0 - TOL && x <= x1 + TOL).collect();
                let zs: Vec<f64> = lz.iter().copied().filter(|&z| z >= z0 - TOL && z <= z1 + TOL).collect();
                let mut grid = vec![vec![String::new(); xs.len()]; zs.len()];
                for (j, &z) in zs.iter().enumerate() {
                    for (i, &x) in xs.iter().enumerate() {
                        let k = key(x, z);
                        let h = match at.get(&k) {
                            Some(h) => h.clone(),
                            None => {
                                let h = hg.next();
                                self.nodes.push(Node { handle: h.clone(), x, y: fl.y, z, support: None, loads: Vec::new() });
                                at.insert(k, h.clone());
                                created.push(h.clone());
                                h
                            }
                        };
                        grid[j][i] = h;
                    }
                }
                let slab = &self.slabs[si];
                for j in 0..zs.len().saturating_sub(1) {
                    for i in 0..xs.len().saturating_sub(1) {
                        plate_counter += 1;
                        // counter-clockwise seen from +Y: (x, z) -> (x, z+) -> (x+, z+) -> (x+, z)
                        self.plates.push(Plate {
                            handle: format!("P{plate_counter}"),
                            nodes: [grid[j][i].clone(), grid[j + 1][i].clone(), grid[j + 1][i + 1].clone(), grid[j][i + 1].clone()],
                            thickness: slab.d,
                            material: slab.material.clone(),
                            slab: slab.handle.clone(),
                            loads: Vec::new(),
                        });
                        reports[si].plates += 1;
                    }
                }
                // loads of its bars, to be put on the plates
                for &b in &members[si] {
                    if self.bars[b].kind != KIND_SLAB {
                        continue;
                    }
                    // a bar claimed by two slabs (overlapping outlines)
                    // gives its loads once
                    if !remove_bars.insert(b) {
                        continue;
                    }
                    reports[si].bars_removed += 1;
                    let Some((pa, pb)) = ends[b] else { continue };
                    for c in &self.bars[b].loads {
                        match bar_load_resultant(pa, pb, c) {
                            Some((f, t)) => {
                                let p = [0, 1, 2].map(|k| pa[k] + (pb[k] - pa[k]) * t);
                                pending_loads.push((si, p, f, c.state));
                                reports[si].loads_moved += 1;
                            }
                            None => reports[si].loads_dropped += 1,
                        }
                    }
                }
            }
            floor_nodes.push((fl.y, created));
        }

        // the other slabs: each on its own mesh in its plane
        let on_floor: HashSet<usize> = floors.iter().flat_map(|f| f.slabs.iter().copied()).collect();
        let mut done = on_floor.clone();
        let mut general_created: Vec<String> = Vec::new();
        for si in 0..self.slabs.len() {
            if on_floor.contains(&si) || members[si].is_empty() {
                continue;
            }
            let mut rep = std::mem::take(&mut reports[si]);
            let mut cx = Ctx { hg: &mut hg, plate_counter: &mut plate_counter, pending: &mut pending_loads, remove_bars: &mut remove_bars, snapped: &mut snapped };
            if let Some(c) = self.mesh_general(si, &members[si], &ends, &mut rep, &mut cx) {
                general_created.extend(c);
                done.insert(si);
            }
            reports[si] = rep;
        }

        // loads of the slab bars onto the plates of their slab (bilinear weights)
        let pidx: HashMap<String, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.clone(), i)).collect();
        let corners = |m: &Model, pi: usize, pidx: &HashMap<String, usize>| -> ([[f64; 3]; 4], bool) {
            let p = &m.plates[pi];
            (p.nodes.clone().map(|h| { let n = &m.nodes[pidx[&h]]; [n.x, n.y, n.z] }), p.nodes[2] == p.nodes[3])
        };
        let mut by_slab: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, p) in self.plates.iter().enumerate() {
            by_slab.entry(p.slab.as_str()).or_default().push(i);
        }
        let mut node_loads: Vec<(usize, NodeLoad)> = Vec::new();
        let put = |m: &Model, pi: usize, w: [f64; 4], f: [f64; 3], state: i32, out: &mut Vec<(usize, NodeLoad)>| {
            for (h, k) in m.plates[pi].nodes.iter().zip(w) {
                if k != 0.0 {
                    out.push((pidx[h], NodeLoad { fx: f[0] * k, fy: f[1] * k, fz: f[2] * k, state, ..Default::default() }));
                }
            }
        };
        for (si, p, f, state) in pending_loads {
            let Some(ps) = by_slab.get(self.slabs[si].handle.as_str()) else {
                reports[si].loads_dropped += 1;
                continue;
            };
            // the plate containing p (or the nearest)
            let mut best: Option<(f64, usize, [f64; 4])> = None;
            for &pi in ps {
                let (c, tri) = corners(self, pi, &pidx);
                let (d, w) = plate_weights(&c, tri, p);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, pi, w));
                }
                if d < 1e-14 {
                    break;
                }
            }
            let Some((_, pi, w)) = best else { continue };
            put(self, pi, w, f, state, &mut node_loads);
        }
        for (i, l) in node_loads {
            self.nodes[i].loads.push(l);
        }

        // remove the slab bars
        let mut k = 0;
        self.bars.retain(|_| {
            let keep = !remove_bars.contains(&k);
            k += 1;
            keep
        });

        // snapping can put two nodes on the same spot and leave bars of zero
        // length: merge the nodes (supports and loads together) and drop
        // those bars (their loads go to the node)
        let floor_ys: Vec<f64> = floors.iter().map(|f| f.y).collect();
        self.merge_coincident(&floor_ys);

        // split the other bars of each floor at the nodes on them
        for (y, created) in &floor_nodes {
            if created.is_empty() {
                continue;
            }
            let pts: Vec<(String, f64, f64)> = created.iter().filter_map(|h| { let n = self.node(h)?; Some((h.clone(), n.x, n.z)) }).collect();
            let mut i = self.bars.len();
            while i > 0 {
                i -= 1;
                let (Some(a), Some(b)) = (self.node(&self.bars[i].ni), self.node(&self.bars[i].nf)) else { continue };
                if (a.y - y).abs() > TOL || (b.y - y).abs() > TOL {
                    continue;
                }
                let (ax, az, bx, bz) = (a.x, a.z, b.x, b.z);
                let (dx, dz) = (bx - ax, bz - az);
                let l2 = dx * dx + dz * dz;
                if l2 <= 0.0 {
                    continue;
                }
                let on: Vec<String> = pts
                    .iter()
                    .filter(|(_, x, z)| {
                        let t = ((x - ax) * dx + (z - az) * dz) / l2;
                        let off = ((x - ax) - t * dx).hypot((z - az) - t * dz);
                        t > 1e-9 && t < 1.0 - 1e-9 && off < TOL
                    })
                    .map(|p| p.0.clone())
                    .collect();
                if !on.is_empty() && !self.split_bar(i, &on) {
                    // triangular loads cannot be split: the beam stays whole
                    // and its middle nodes are only on the plates
                }
            }
        }

        self.split_bars_at_nodes(&general_created);

        // drop nodes without elements (old grillage nodes); their own loads
        // go to the plate under them
        let used_nodes: HashSet<String> = self.bars.iter().flat_map(|b| [b.ni.clone(), b.nf.clone()]).chain(self.plates.iter().flat_map(|p| p.nodes.iter().cloned())).collect();
        let orphan_loads: Vec<([f64; 3], NodeLoad)> = self
            .nodes
            .iter()
            .filter(|n| !used_nodes.contains(&n.handle) && n.support.is_none())
            .flat_map(|n| n.loads.iter().map(move |l| ([n.x, n.y, n.z], *l)))
            .collect();
        self.nodes.retain(|n| used_nodes.contains(&n.handle) || n.support.is_some());
        let mut lost = 0;
        if !orphan_loads.is_empty() {
            let pidx: HashMap<String, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.clone(), i)).collect();
            let boxes: Vec<Option<([[f64; 3]; 4], bool, [f64; 3], [f64; 3])>> = self
                .plates
                .iter()
                .map(|p| {
                    let c: Option<Vec<[f64; 3]>> = p.nodes.iter().map(|h| pidx.get(h).map(|&i| [self.nodes[i].x, self.nodes[i].y, self.nodes[i].z])).collect();
                    let c: [[f64; 3]; 4] = c?.try_into().ok()?;
                    let lo = c.iter().fold([f64::MAX; 3], |a, q| [0, 1, 2].map(|k| a[k].min(q[k])));
                    let hi = c.iter().fold([f64::MIN; 3], |a, q| [0, 1, 2].map(|k| a[k].max(q[k])));
                    Some((c, p.nodes[2] == p.nodes[3], lo, hi))
                })
                .collect();
            let mut adds: Vec<(usize, NodeLoad)> = Vec::new();
            for (p, l) in orphan_loads {
                let mut best: Option<(f64, usize, [f64; 4])> = None;
                for (pi, b) in boxes.iter().enumerate() {
                    let Some((c, tri, lo, hi)) = b else { continue };
                    if (0..3).any(|k| p[k] < lo[k] - TOL || p[k] > hi[k] + TOL) {
                        continue;
                    }
                    let (d, w) = plate_weights(c, *tri, p);
                    if d < 4.0 * TOL * TOL && best.is_none_or(|b| d < b.0) {
                        best = Some((d, pi, w));
                    }
                }
                let Some((_, pi, w)) = best else {
                    lost += 1;
                    continue;
                };
                for (h, k) in self.plates[pi].nodes.iter().zip(w) {
                    if k != 0.0 {
                        adds.push((pidx[h], NodeLoad { fx: l.fx * k, fy: l.fy * k, fz: l.fz * k, state: l.state, ..Default::default() }));
                    }
                }
            }
            for (i, l) in adds {
                self.nodes[i].loads.push(l);
            }
        }
        if let Some(r) = reports.first_mut() {
            r.node_loads_lost = lost;
        }

        // slabs not planar or not convex: plates on their grillage nodes
        if std::env::var_os("ESTRU3D_DEBUG").is_some() {
            for (si, s) in self.slabs.iter().enumerate() {
                if !done.contains(&si) && !members[si].is_empty() {
                    eprintln!("mesh: slab #{} ({}) kept on its grillage nodes", si + 1, s.name);
                }
            }
        }
        if done.len() < self.slabs.iter().enumerate().filter(|(si, _)| !members[*si].is_empty()).count() {
            let rest = self.slabs_to_plates();
            for (si, r) in rest.into_iter().enumerate() {
                if !done.contains(&si) && r.plates > 0 {
                    reports[si] = r;
                }
            }
        }
        if let Some(r) = reports.first_mut() {
            r.snapped = snapped.0;
            r.snap_max = snapped.1;
        }
        self.refresh_totals();
        reports
    }

    /// Merges nodes at the same position on the given levels; bars of zero
    /// length left by it are removed, their loads put on the node.
    fn merge_coincident(&mut self, levels: &[f64]) {
        let key = |n: &Node| ((n.x / TOL).round() as i64, (n.y / TOL).round() as i64, (n.z / TOL).round() as i64);
        let mut first: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let mut rename: HashMap<String, String> = HashMap::new();
        for i in 0..self.nodes.len() {
            if !levels.iter().any(|&y| (self.nodes[i].y - y).abs() < TOL) {
                continue;
            }
            let k = key(&self.nodes[i]);
            match first.get(&k) {
                None => {
                    first.insert(k, i);
                }
                Some(&j) => {
                    rename.insert(self.nodes[i].handle.clone(), self.nodes[j].handle.clone());
                    let (sup, loads) = (self.nodes[i].support, std::mem::take(&mut self.nodes[i].loads));
                    let keep = &mut self.nodes[j];
                    keep.loads.extend(loads);
                    if let Some(s) = sup {
                        let k = keep.support.get_or_insert_with(Support::default);
                        k.rx |= s.rx;
                        k.ry |= s.ry;
                        k.rz |= s.rz;
                        k.rmx |= s.rmx;
                        k.rmy |= s.rmy;
                        k.rmz |= s.rmz;
                    }
                }
            }
        }
        if rename.is_empty() {
            return;
        }
        let r = |h: &mut String| {
            if let Some(n) = rename.get(h.as_str()) {
                *h = n.clone();
            }
        };
        for b in &mut self.bars {
            r(&mut b.ni);
            r(&mut b.nf);
        }
        for p in &mut self.plates {
            p.nodes.iter_mut().for_each(r);
        }
        for s in &mut self.slabs {
            s.nodes.iter_mut().for_each(r);
        }
        for w in &mut self.walls {
            w.nodes.iter_mut().for_each(r);
        }
        for v in &mut self.beams {
            r(&mut v.node1);
            r(&mut v.node2);
        }
        for c in &mut self.columns {
            r(&mut c.node1);
            r(&mut c.node2);
        }
        self.nodes.retain(|n| !rename.contains_key(&n.handle));
        // zero-length bars: their loads (resultants) on the node
        let mut moved: Vec<(String, NodeLoad)> = Vec::new();
        for b in self.bars.iter().filter(|b| b.ni == b.nf) {
            for c in &b.loads {
                let f = match c.kind % 20 {
                    1 => 1.0,
                    2 | 5 | 6 => 0.0, // no length, no load
                    3 => c.b,
                    _ => 0.0,
                };
                if f != 0.0 && c.kind > 20 {
                    moved.push((b.ni.clone(), NodeLoad { fx: c.px * f, fy: c.py * f, fz: c.pz * f, state: c.state, ..Default::default() }));
                }
            }
        }
        for (h, l) in moved {
            if let Some(n) = self.nodes.iter_mut().find(|n| n.handle == h) {
                n.loads.push(l);
            }
        }
        self.bars.retain(|b| b.ni != b.nf);
    }

    pub(crate) fn handles_in_use(&self) -> HashSet<String> {
        let mut s: HashSet<String> = HashSet::new();
        s.extend(self.nodes.iter().map(|n| n.handle.clone()));
        s.extend(self.bars.iter().map(|b| b.handle.clone()));
        s.extend(self.slabs.iter().map(|x| x.handle.clone()));
        s.extend(self.walls.iter().map(|x| x.handle.clone()));
        s.extend(self.beams.iter().map(|x| x.handle.clone()));
        s.extend(self.columns.iter().map(|x| x.handle.clone()));
        s
    }
}

/// Grid lines: the hard values, those closer than `snap` merged into one
/// (their mean; the nodes are moved onto it), plus the soft values that are
/// not too close to a line already kept: 30 % of the soft spacing around
/// it, so a grillage line 1 cm away from a beam does not make a sliver.
fn merge_lines(primary: Vec<f64>, hard: Vec<f64>, soft: Vec<f64>, snap: f64) -> Vec<f64> {
    let dedup = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < TOL);
        v
    };
    let primary = dedup(primary);
    let hard = {
        // (value, is a slab edge)
        let mut h: Vec<(f64, bool)> = primary.iter().map(|&v| (v, true)).chain(dedup(hard).into_iter().map(|v| (v, false))).collect();
        h.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<f64> = Vec::new();
        let mut group: Vec<(f64, bool)> = Vec::new();
        let close = |g: &[(f64, bool)]| {
            let edges: Vec<f64> = g.iter().filter(|e| e.1).map(|e| e.0).collect();
            let v: &Vec<f64> = &if edges.is_empty() { g.iter().map(|e| e.0).collect() } else { edges };
            v.iter().sum::<f64>() / v.len() as f64
        };
        for e in h {
            if group.last().is_some_and(|l: &(f64, bool)| e.0 - l.0 > snap) {
                out.push(close(&group));
                group.clear();
            }
            group.push(e);
        }
        if !group.is_empty() {
            out.push(close(&group));
        }
        out
    };
    let soft = dedup(soft);
    // local spacing of the soft lines
    let spacing = |i: usize| -> f64 {
        let mut s = f64::MAX;
        if i > 0 {
            s = s.min(soft[i] - soft[i - 1]);
        }
        if i + 1 < soft.len() {
            s = s.min(soft[i + 1] - soft[i]);
        }
        if s == f64::MAX { 1.0 } else { s }
    };
    let mut lines = hard.clone();
    for (i, &v) in soft.iter().enumerate() {
        let lim = 0.3 * spacing(i);
        if lines.iter().all(|&h| (h - v).abs() > lim.max(snap)) {
            lines.push(v);
        }
    }
    dedup(lines)
}

/// A node of a mesh row: the row's ends or a column line.
#[derive(Clone, Copy)]
enum RowEnd {
    L,
    C(f64),
    R,
}

impl RowEnd {
    fn order(self) -> f64 {
        match self {
            RowEnd::L => f64::NEG_INFINITY,
            RowEnd::C(u) => u,
            RowEnd::R => f64::INFINITY,
        }
    }
    fn same(self, o: RowEnd) -> bool {
        match (self, o) {
            (RowEnd::L, RowEnd::L) | (RowEnd::R, RowEnd::R) => true,
            (RowEnd::C(a), RowEnd::C(b)) => (a - b).abs() < TOL,
            _ => false,
        }
    }
}

/// What one slab's own mesh adds to the shared lists of `mesh_slabs`.
struct Ctx<'a> {
    hg: &'a mut Handles,
    plate_counter: &'a mut usize,
    pending: &'a mut Vec<(usize, [f64; 3], [f64; 3], i32)>,
    remove_bars: &'a mut HashSet<usize>,
    snapped: &'a mut (usize, f64),
}

impl Model {
    /// Own mesh of one planar, convex slab in its own plane (slabs that
    /// are not on an axis-aligned floor: a skewed side, inclined flights,
    /// rotated wings). Rows along the slab's sides that are parallel (or
    /// its longest side); each row runs from side to side through the
    /// column lines (beam, column and neighbour mesh nodes, its own
    /// grillage), so the elements are rectangles except where a row is
    /// shorter than the next one along a skewed side (triangles there).
    /// Sides already meshed by a neighbour keep the neighbour's nodes.
    /// Returns the new nodes, or None when the slab is not planar/convex.
    fn mesh_general(&mut self, si: usize, members: &[usize], ends: &[Option<([f64; 3], [f64; 3])>], rep: &mut SlabFem, cx: &mut Ctx) -> Option<Vec<String>> {
        let pos = |m: &Model, h: &str| m.node(h).map(|n| [n.x, n.y, n.z]);
        let mut cs: Vec<[f64; 3]> = Vec::new();
        for h in &self.slabs[si].nodes {
            let p = pos(self, h)?;
            if !cs.iter().any(|q| norm(sub(*q, p)) < TOL) {
                cs.push(p);
            }
        }
        if cs.len() < 3 {
            return None;
        }
        let c0 = cs.iter().fold([0.0; 3], |a, p| add(a, *p)).map(|v| v / cs.len() as f64);
        // normal: the largest cross product of corner pairs about the centroid
        let mut n = [0.0; 3];
        for i in 0..cs.len() {
            for j in i + 1..cs.len() {
                let c = cross(sub(cs[i], c0), sub(cs[j], c0));
                let c = if dot(c, n) < 0.0 { c.map(|v| -v) } else { c };
                if norm(c) > norm(n) {
                    n = c;
                }
            }
        }
        if norm(n) < 1e-12 {
            return None;
        }
        let mut n = unit(n);
        if n[1] < 0.0 || (n[1].abs() < 1e-9 && (n[0] < 0.0 || (n[0].abs() < 1e-9 && n[2] < 0.0))) {
            n = n.map(|v| -v);
        }
        let size = cs.iter().map(|p| norm(sub(*p, c0))).fold(0.0, f64::max);
        let plane_tol = (1e-3 * size).max(TOL);
        if cs.iter().any(|p| dot(sub(*p, c0), n).abs() > plane_tol) {
            return None;
        }
        // corners counter-clockwise about n
        let (a, b) = {
            let a = unit(sub(cs[0], c0));
            (a, cross(n, a))
        };
        cs.sort_by(|p, q| {
            let ang = |p: &[f64; 3]| dot(sub(*p, c0), b).atan2(dot(sub(*p, c0), a));
            ang(p).total_cmp(&ang(q))
        });
        // drop corners on a straight side
        let mut i = 0;
        while i < cs.len() && cs.len() > 3 {
            let (p, q, r) = (cs[(i + cs.len() - 1) % cs.len()], cs[i], cs[(i + 1) % cs.len()]);
            if norm(cross(sub(q, p), sub(r, q))) < 1e-6 * norm(sub(r, p)).powi(2) {
                cs.remove(i);
            } else {
                i += 1;
            }
        }
        let k = cs.len();
        if (0..k).any(|i| dot(cross(sub(cs[(i + 1) % k], cs[i]), sub(cs[(i + 2) % k], cs[(i + 1) % k])), n) <= 0.0) {
            return None;
        }
        // row direction e1: a side with a parallel opposite one, the most
        // aligned with a global axis; else the longest side
        let sides: Vec<[f64; 3]> = (0..k).map(|i| sub(cs[(i + 1) % k], cs[i])).collect();
        let axis = |d: [f64; 3]| { let u = unit(d); u[0].abs().max(u[1].abs()).max(u[2].abs()) };
        let mut cand: Vec<usize> = (0..k).filter(|&i| (0..k).any(|j| j != i && norm(cross(unit(sides[i]), unit(sides[j]))) < 1e-3)).collect();
        if cand.is_empty() {
            cand = (0..k).collect();
            cand.sort_by(|&i, &j| norm(sides[j]).total_cmp(&norm(sides[i])));
            cand.truncate(1);
        }
        let best = *cand.iter().max_by(|&&i, &&j| (axis(sides[i]), norm(sides[i])).partial_cmp(&(axis(sides[j]), norm(sides[j]))).unwrap()).unwrap();
        let mut e1 = unit(sides[best]);
        let dom = (0..3).max_by(|&x, &y| e1[x].abs().total_cmp(&e1[y].abs())).unwrap();
        if e1[dom] < 0.0 {
            e1 = e1.map(|v| -v);
        }
        let e2 = cross(n, e1);
        let o = cs[0];
        let uv = |p: [f64; 3]| [dot(sub(p, o), e1), dot(sub(p, o), e2)];
        let xyz = |u: f64, v: f64| add(o, add(e1.map(|c| c * u), e2.map(|c| c * v)));
        let poly: Vec<[f64; 2]> = cs.iter().map(|p| uv(*p)).collect();
        let side_has = |i: usize, q: [f64; 2]| -> bool {
            let (p, r) = (poly[i], poly[(i + 1) % k]);
            let d = [r[0] - p[0], r[1] - p[1]];
            let l2 = d[0] * d[0] + d[1] * d[1];
            let t = ((q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1]) / l2;
            let off = ((q[0] - p[0]) - t * d[0]).hypot((q[1] - p[1]) - t * d[1]);
            (-1e-9..=1.0 + 1e-9).contains(&t) && off < TOL
        };
        let on_side = |q: [f64; 2]| -> Option<usize> { (0..k).find(|&i| side_has(i, q)) };
        let inside = |q: [f64; 2]| (0..k).all(|i| {
            let (p, r) = (poly[i], poly[(i + 1) % k]);
            (r[0] - p[0]) * (q[1] - p[1]) - (r[1] - p[1]) * (q[0] - p[0]) >= -TOL * ((r[0] - p[0]).hypot(r[1] - p[1]))
        });
        let is_corner = |q: [f64; 2]| poly.iter().any(|c| (c[0] - q[0]).hypot(c[1] - q[1]) < TOL);

        // hard nodes: used by plates, other bars or supports; soft: the grillage
        let mut hard_set: HashSet<&str> = self.plates.iter().flat_map(|p| p.nodes.iter().map(|h| h.as_str())).collect();
        hard_set.extend(self.bars.iter().filter(|b| b.kind != KIND_SLAB).flat_map(|b| [b.ni.as_str(), b.nf.as_str()]));
        let plate_nodes: HashSet<&str> = self.plates.iter().flat_map(|p| p.nodes.iter().map(|h| h.as_str())).collect();
        let mut hard: Vec<(usize, [f64; 2])> = Vec::new();
        let mut on_plane: Vec<usize> = Vec::new();
        for (i, nd) in self.nodes.iter().enumerate() {
            let p = [nd.x, nd.y, nd.z];
            if dot(sub(p, o), n).abs() > plane_tol {
                continue;
            }
            let q = uv(p);
            if !inside(q) {
                continue;
            }
            on_plane.push(i);
            if hard_set.contains(nd.handle.as_str()) || nd.support.is_some() {
                hard.push((i, q));
            }
        }
        let soft: Vec<[f64; 2]> = members
            .iter()
            .filter(|&&b| self.bars[b].kind == KIND_SLAB)
            .flat_map(|&b| [self.bars[b].ni.as_str(), self.bars[b].nf.as_str()])
            .filter_map(|h| pos(self, h))
            .map(uv)
            .filter(|q| inside(*q))
            .collect();
        // snap: a tenth of the grillage spacing (median length of its bars)
        let mut lens: Vec<f64> = members
            .iter()
            .filter(|&&b| self.bars[b].kind == KIND_SLAB)
            .filter_map(|&b| Some(norm(sub(pos(self, &self.bars[b].ni)?, pos(self, &self.bars[b].nf)?))))
            .filter(|l| *l > TOL)
            .collect();
        lens.sort_by(f64::total_cmp);
        let snap = if lens.is_empty() { 0.05 * size } else { 0.1 * lens[lens.len() / 2] }.max(TOL);
        // values closer than `snap` as one (their mean): the grillage lines
        // of a slab with a skewed side lean a little
        let cluster = |mut v: Vec<f64>| -> Vec<f64> {
            v.sort_by(f64::total_cmp);
            let mut out = Vec::new();
            let mut g: Vec<f64> = Vec::new();
            for x in v {
                if g.last().is_some_and(|l| x - l > snap) {
                    out.push(g.iter().sum::<f64>() / g.len() as f64);
                    g.clear();
                }
                g.push(x);
            }
            if !g.is_empty() {
                out.push(g.iter().sum::<f64>() / g.len() as f64);
            }
            out
        };
        // rows through the mesh nodes of a neighbour on a side that is not a
        // row itself, so the row ends are those nodes
        let fixed_v: Vec<f64> = hard
            .iter()
            .filter(|(i, q)| plate_nodes.contains(self.nodes[*i].handle.as_str()) && !is_corner(*q))
            .filter(|(_, q)| on_side(*q).is_some_and(|s| (poly[s][1] - poly[(s + 1) % k][1]).abs() >= TOL))
            .map(|(_, q)| q[1])
            .collect();
        let lines = |c: usize| -> Vec<f64> {
            let mut corner: Vec<f64> = poly.iter().map(|q| q[c]).collect();
            if c == 1 {
                corner.extend(&fixed_v);
            }
            let l = merge_lines(corner.clone(), hard.iter().map(|h| h.1[c]).collect(), cluster(soft.iter().map(|q| q[c]).collect()), snap);
            let mut out = corner.clone();
            out.extend(l.into_iter().filter(|v| corner.iter().all(|c| (c - v).abs() > snap)));
            out.sort_by(f64::total_cmp);
            out.dedup_by(|a, b| (*a - *b).abs() < TOL);
            out
        };
        let (cols, rows) = (lines(0), lines(1));
        let nearest = |l: &[f64], v: f64| l.iter().copied().min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).filter(|l| (l - v).abs() <= snap);

        // hard nodes onto the lines (along their side when on one)
        for &(i, q) in &hard {
            // corners and the mesh of a neighbour stay
            if is_corner(q) || plate_nodes.contains(self.nodes[i].handle.as_str()) {
                continue;
            }
            let (mut u, mut v) = (nearest(&cols, q[0]).unwrap_or(q[0]), nearest(&rows, q[1]).unwrap_or(q[1]));
            if let Some(s) = on_side(q) {
                let (p, r) = (poly[s], poly[(s + 1) % k]);
                if (r[1] - p[1]).abs() < TOL {
                    v = q[1];
                } else if (r[0] - p[0]).abs() < TOL {
                    u = q[0];
                } else {
                    let t = ((v - p[1]) / (r[1] - p[1])).clamp(0.0, 1.0);
                    u = p[0] + t * (r[0] - p[0]);
                    v = p[1] + t * (r[1] - p[1]);
                }
            }
            let d = (u - q[0]).hypot(v - q[1]);
            if d > 1e-12 && !is_corner([u, v]) {
                let p = xyz(u, v);
                let nd = &mut self.nodes[i];
                (nd.x, nd.y, nd.z) = (p[0], p[1], p[2]);
                cx.snapped.0 += 1;
                cx.snapped.1 = cx.snapped.1.max(d);
            }
        }

        // nodes of the plane by position
        let key = |p: [f64; 3]| ((p[0] / TOL).round() as i64, (p[1] / TOL).round() as i64, (p[2] / TOL).round() as i64);
        let mut at: HashMap<(i64, i64, i64), String> = HashMap::new();
        for &i in &on_plane {
            let nd = &self.nodes[i];
            let e = at.entry(key([nd.x, nd.y, nd.z])).or_insert_with(|| nd.handle.clone());
            if hard_set.contains(nd.handle.as_str()) {
                *e = nd.handle.clone();
            }
        }
        // existing mesh nodes on each side (a neighbour already meshed)
        let side_nodes: Vec<Vec<f64>> = (0..k)
            .map(|s| {
                let mut v: Vec<f64> = on_plane
                    .iter()
                    .filter(|&&i| plate_nodes.contains(self.nodes[i].handle.as_str()))
                    .map(|&i| uv([self.nodes[i].x, self.nodes[i].y, self.nodes[i].z]))
                    .filter(|q| on_side(*q) == Some(s) && !is_corner(*q))
                    .map(|q| q[0])
                    .collect();
                v.sort_by(f64::total_cmp);
                v
            })
            .collect();

        // parts of each side along a row covered by a neighbour's elements
        let pidx: HashMap<&str, usize> = on_plane.iter().map(|&i| (self.nodes[i].handle.as_str(), i)).collect();
        let mut covered: Vec<Vec<(f64, f64)>> = vec![Vec::new(); k];
        for p in &self.plates {
            for e in 0..4 {
                let (Some(&i), Some(&j)) = (pidx.get(p.nodes[e].as_str()), pidx.get(p.nodes[(e + 1) % 4].as_str())) else { continue };
                if i == j {
                    continue;
                }
                let (a, b) = (uv([self.nodes[i].x, self.nodes[i].y, self.nodes[i].z]), uv([self.nodes[j].x, self.nodes[j].y, self.nodes[j].z]));
                if (a[1] - b[1]).abs() < TOL {
                    // a corner is on two sides
                    for s in (0..k).filter(|&s| side_has(s, a) && side_has(s, b)) {
                        covered[s].push((a[0].min(b[0]), a[0].max(b[0])));
                    }
                }
            }
        }
        let vmin = poly.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
        let vmax = poly.iter().map(|q| q[1]).fold(f64::MIN, f64::max);
        let mut created = Vec::new();
        let mut grid: Vec<Vec<(RowEnd, String)>> = Vec::new();
        for &v in rows.iter().filter(|&&v| v >= vmin - TOL && v <= vmax + TOL) {
            // the row's ends on the outline
            let mut us: Vec<f64> = Vec::new();
            let mut side_row = None;
            for s in 0..k {
                let (p, r) = (poly[s], poly[(s + 1) % k]);
                if (p[1] - v).abs() < TOL && (r[1] - v).abs() < TOL {
                    us.extend([p[0], r[0]]);
                    side_row = Some(s);
                } else if (p[1] - v) * (r[1] - v) <= 0.0 && (r[1] - p[1]).abs() > 0.0 {
                    us.push(p[0] + (v - p[1]) / (r[1] - p[1]) * (r[0] - p[0]));
                }
            }
            if us.is_empty() {
                continue;
            }
            let ul = us.iter().copied().fold(f64::MAX, f64::min);
            let ur = us.iter().copied().fold(f64::MIN, f64::max);
            let mut ids: Vec<(RowEnd, f64)> = vec![(RowEnd::L, ul)];
            if ur - ul > TOL {
                match side_row.filter(|&s| !side_nodes[s].is_empty() || !covered[s].is_empty()) {
                    Some(s) => {
                        // the neighbour's nodes, and the own columns where no
                        // neighbour element lies along the side
                        let mut c: Vec<f64> = side_nodes[s].iter().copied().filter(|&u| u > ul + TOL && u < ur - TOL).collect();
                        let free = |u: f64| !covered[s].iter().any(|&(a, b)| u > a - snap && u < b + snap) && c.iter().all(|&n| (n - u).abs() > snap);
                        let add: Vec<f64> = cols.iter().copied().filter(|&u| u > ul + snap && u < ur - snap && free(u)).collect();
                        c.extend(add);
                        c.sort_by(f64::total_cmp);
                        c.dedup_by(|a, b| (*a - *b).abs() < TOL);
                        ids.extend(c.into_iter().map(|u| (RowEnd::C(nearest(&cols, u).unwrap_or(u)), u)));
                    }
                    None => {
                        let m = if side_row.is_some() { TOL } else { snap };
                        ids.extend(cols.iter().filter(|&&c| c > ul + m && c < ur - m).map(|&c| (RowEnd::C(c), c)));
                    }
                }
                ids.push((RowEnd::R, ur));
            }
            let row: Vec<(RowEnd, String)> = ids
                .into_iter()
                .map(|(id, u)| {
                    let p = xyz(u, v);
                    let h = match at.get(&key(p)) {
                        Some(h) => h.clone(),
                        None => {
                            let h = cx.hg.next();
                            self.nodes.push(Node { handle: h.clone(), x: p[0], y: p[1], z: p[2], support: None, loads: Vec::new() });
                            at.insert(key(p), h.clone());
                            created.push(h.clone());
                            h
                        }
                    };
                    (id, h)
                })
                .collect();
            grid.push(row);
        }

        // strips between consecutive rows
        let slab = &self.slabs[si];
        let mut new_plates: Vec<[String; 4]> = Vec::new();
        for w in grid.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let (mut i, mut j) = (0, 0);
            while i + 1 < a.len() || j + 1 < b.len() {
                let (na, nb) = (i + 1 < a.len(), j + 1 < b.len());
                if na && nb && a[i + 1].0.same(b[j + 1].0) {
                    new_plates.push([a[i].1.clone(), a[i + 1].1.clone(), b[j + 1].1.clone(), b[j].1.clone()]);
                    i += 1;
                    j += 1;
                } else if na && (!nb || a[i + 1].0.order() < b[j + 1].0.order()) {
                    new_plates.push([a[i].1.clone(), a[i + 1].1.clone(), b[j].1.clone(), b[j].1.clone()]);
                    i += 1;
                } else {
                    new_plates.push([a[i].1.clone(), b[j + 1].1.clone(), b[j].1.clone(), b[j].1.clone()]);
                    j += 1;
                }
            }
        }
        for nodes in new_plates {
            let distinct: HashSet<&String> = nodes.iter().collect();
            if distinct.len() < 3 {
                continue;
            }
            if distinct.len() == 3 {
                rep.triangles += 1;
            }
            *cx.plate_counter += 1;
            self.plates.push(Plate { handle: format!("P{}", cx.plate_counter), nodes, thickness: slab.d, material: slab.material.clone(), slab: slab.handle.clone(), loads: Vec::new() });
            rep.plates += 1;
        }
        // loads of its bars, to be put on the plates
        for &bi in members {
            if self.bars[bi].kind != KIND_SLAB {
                continue;
            }
            if !cx.remove_bars.insert(bi) {
                continue;
            }
            rep.bars_removed += 1;
            let Some((pa, pb)) = ends[bi] else { continue };
            for c in &self.bars[bi].loads {
                match bar_load_resultant(pa, pb, c) {
                    Some((f, t)) => {
                        cx.pending.push((si, [0, 1, 2].map(|q| pa[q] + (pb[q] - pa[q]) * t), f, c.state));
                        rep.loads_moved += 1;
                    }
                    None => rep.loads_dropped += 1,
                }
            }
        }
        Some(created)
    }

    /// Splits the bars at the given nodes lying inside them (other than
    /// their ends). Triangular loads cannot be split: such bars stay whole.
    pub(crate) fn split_bars_at_nodes(&mut self, created: &[String]) {
        if created.is_empty() {
            return;
        }
        let idx: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
        let pts: Vec<(String, [f64; 3])> = created.iter().filter_map(|h| idx.get(h.as_str()).map(|&i| { let n = &self.nodes[i]; (h.clone(), [n.x, n.y, n.z]) })).collect();
        let lo = pts.iter().fold([f64::MAX; 3], |a, p| [0, 1, 2].map(|k| a[k].min(p.1[k])));
        let hi = pts.iter().fold([f64::MIN; 3], |a, p| [0, 1, 2].map(|k| a[k].max(p.1[k])));
        let ends: Vec<Option<([f64; 3], [f64; 3])>> = self
            .bars
            .iter()
            .map(|b| match (idx.get(b.ni.as_str()), idx.get(b.nf.as_str())) {
                (Some(&a), Some(&c)) => Some(([self.nodes[a].x, self.nodes[a].y, self.nodes[a].z], [self.nodes[c].x, self.nodes[c].y, self.nodes[c].z])),
                _ => None,
            })
            .collect();
        drop(idx);
        let mut todo: Vec<(usize, Vec<String>)> = Vec::new();
        for (i, e) in ends.iter().enumerate() {
            let Some((a, c)) = e else { continue };
            if (0..3).any(|k| a[k].max(c[k]) < lo[k] - TOL || a[k].min(c[k]) > hi[k] + TOL) {
                continue;
            }
            let d = sub(*c, *a);
            let l2 = dot(d, d);
            if l2 <= 0.0 {
                continue;
            }
            let on: Vec<String> = pts
                .iter()
                .filter(|(_, p)| {
                    let t = dot(sub(*p, *a), d) / l2;
                    t > 1e-9 && t < 1.0 - 1e-9 && norm(sub(sub(*p, *a), d.map(|v| v * t))) < TOL
                })
                .map(|p| p.0.clone())
                .collect();
            if !on.is_empty() {
                todo.push((i, on));
            }
        }
        for (i, on) in todo.into_iter().rev() {
            let _ = self.split_bar(i, &on);
        }
    }
}

/// Where a point falls on an element (a quad, or a triangle with its last
/// node repeated): squared distance to it and the weight of each node
/// (bilinear on quads, barycentric on triangles; the nearest point when
/// outside).
fn plate_weights(c: &[[f64; 3]; 4], tri: bool, p: [f64; 3]) -> (f64, [f64; 4]) {
    let n = if tri { cross(sub(c[1], c[0]), sub(c[2], c[0])) } else { cross(sub(c[2], c[0]), sub(c[3], c[1])) };
    if norm(n) == 0.0 {
        return (f64::MAX, [0.0; 4]);
    }
    let n = unit(n);
    let e1 = unit(sub(c[1], c[0]));
    let e2 = cross(n, e1);
    let q = |x: [f64; 3]| [dot(sub(x, c[0]), e1), dot(sub(x, c[0]), e2)];
    let h = dot(sub(p, c[0]), n);
    let pp = q(p);
    let qs = c.map(q);
    let w = if tri {
        let (a, b, d) = (qs[0], qs[1], qs[2]);
        let det = (b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1]);
        let l1 = ((pp[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (pp[1] - a[1])) / det;
        let l2 = ((b[0] - a[0]) * (pp[1] - a[1]) - (pp[0] - a[0]) * (b[1] - a[1])) / det;
        let mut l = [1.0 - l1 - l2, l1, l2].map(|v: f64| v.max(0.0));
        let s: f64 = l.iter().sum();
        l = l.map(|v| v / s);
        [l[0], l[1], l[2], 0.0]
    } else {
        let nat = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let (mut r, mut s) = (0.0f64, 0.0f64);
        for _ in 0..25 {
            let mut x = [0.0; 2];
            let mut jr = [0.0; 2];
            let mut js = [0.0; 2];
            for i in 0..4 {
                let (ri, si) = (nat[i][0], nat[i][1]);
                let nn = 0.25 * (1.0 + r * ri) * (1.0 + s * si);
                let nr = 0.25 * ri * (1.0 + s * si);
                let ns = 0.25 * si * (1.0 + r * ri);
                for k in 0..2 {
                    x[k] += nn * qs[i][k];
                    jr[k] += nr * qs[i][k];
                    js[k] += ns * qs[i][k];
                }
            }
            let f = [x[0] - pp[0], x[1] - pp[1]];
            let det = jr[0] * js[1] - js[0] * jr[1];
            if det.abs() < 1e-300 {
                break;
            }
            let dr = (f[0] * js[1] - js[0] * f[1]) / det;
            let ds = (jr[0] * f[1] - f[0] * jr[1]) / det;
            r = (r - dr).clamp(-2.0, 2.0);
            s = (s - ds).clamp(-2.0, 2.0);
            if dr.abs() + ds.abs() < 1e-12 {
                break;
            }
        }
        let (r, s) = (r.clamp(-1.0, 1.0), s.clamp(-1.0, 1.0));
        nat.map(|a| 0.25 * (1.0 + r * a[0]) * (1.0 + s * a[1]))
    };
    let mut x = [0.0; 2];
    for i in 0..4 {
        for k in 0..2 {
            x[k] += w[i] * qs[i][k];
        }
    }
    let d2 = (x[0] - pp[0]).powi(2) + (x[1] - pp[1]).powi(2) + h * h;
    (d2, w)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = norm(a);
    a.map(|v| v / l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::SlabSpec;
    use crate::fem::SlabModel;

    fn spec(c: [[f64; 3]; 4], s: f64) -> SlabSpec {
        SlabSpec { corners: c, spacing: s, thickness: 0.12, material: "Hormigon_H21".into(), lightening: 1.0, g: 150.0, g_state: 2, p: 200.0, p_state: 3 }
    }

    #[test]
    fn regular_grid_gives_the_grillage_mesh() {
        let mut m = Model::default();
        m.add_slab(&spec([[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 3.0], [0.0, 3.0, 3.0]], 0.5));
        let n0 = m.nodes.len();
        let rep = m.mesh_slabs();
        assert_eq!(rep[0].plates, 48);
        assert_eq!(m.nodes.len(), n0, "same nodes as the grillage");
        let total = |s: i32| -> f64 { m.nodes.iter().flat_map(|n| n.loads.iter()).filter(|c| c.state == s).map(|c| c.fy).sum() };
        assert!((total(2) + 150.0 * 12.0).abs() < 1e-9);
    }

    #[test]
    fn neighbours_on_different_grids_get_quads_only() {
        let mut m = Model::default();
        m.add_slab(&spec([[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 4.0], [0.0, 3.0, 4.0]], 1.0));
        m.add_slab(&spec([[4.0, 3.0, 0.0], [7.0, 3.0, 0.0], [7.0, 3.0, 4.0], [4.0, 3.0, 4.0]], 0.75));
        let (f, rep) = m.with_slab_model(SlabModel::Fem);
        assert!(rep.iter().all(|r| r.triangles == 0), "{rep:?}");
        // every plate is a rectangle with 4 distinct nodes
        for p in &f.plates {
            let mut n = p.nodes.to_vec();
            n.sort();
            n.dedup();
            assert_eq!(n.len(), 4);
        }
        // shared edge x = 4: both slabs use the same nodes there
        let on_edge = |slab: &str| -> HashSet<String> {
            f.plates.iter().filter(|p| p.slab == slab).flat_map(|p| p.nodes.iter().cloned()).filter(|h| (f.node(h).unwrap().x - 4.0).abs() < 1e-9).collect()
        };
        assert_eq!(on_edge(&f.slabs[0].handle), on_edge(&f.slabs[1].handle));
        let total: f64 = f.nodes.iter().flat_map(|n| n.loads.iter()).filter(|c| c.state == 2).map(|c| c.fy).sum();
        assert!((total + 150.0 * 28.0).abs() < 1e-9, "{total}");
        assert!(f.bars.is_empty());
    }

    /// Nodes of an element lying inside an edge of another one (the mesh
    /// would not be conforming there).
    fn hanging_nodes(f: &Model) -> usize {
        let p = |h: &String| { let n = f.node(h).unwrap(); [n.x, n.y, n.z] };
        let nodes: HashSet<&String> = f.plates.iter().flat_map(|q| q.nodes.iter()).collect();
        let mut bad = 0;
        for q in &f.plates {
            for e in 0..4 {
                let (a, b) = (&q.nodes[e], &q.nodes[(e + 1) % 4]);
                if a == b {
                    continue;
                }
                let (pa, pb) = (p(a), p(b));
                let d = sub(pb, pa);
                for h in &nodes {
                    if *h == a || *h == b {
                        continue;
                    }
                    let w = sub(p(h), pa);
                    let t = dot(w, d) / dot(d, d);
                    if t > 1e-6 && t < 1.0 - 1e-6 && norm(sub(w, d.map(|v| v * t))) < 1e-6 {
                        bad += 1;
                    }
                }
            }
        }
        bad
    }

    /// Vertical load of a state, on nodes and bars.
    fn state_total(f: &Model, s: i32) -> f64 {
        let ends = f.bar_ends_xyz();
        let bars: f64 = f
            .bars
            .iter()
            .zip(&ends)
            .flat_map(|(b, e)| b.loads.iter().filter(|c| c.state == s).filter_map(move |c| e.and_then(|(pa, pb)| bar_load_resultant(pa, pb, c))))
            .map(|(f, _)| f[1])
            .sum();
        bars + f.nodes.iter().flat_map(|n| n.loads.iter()).filter(|c| c.state == s).map(|c| c.fy).sum::<f64>()
    }

    #[test]
    fn skewed_side_next_to_a_rectangle() {
        let mut m = Model::default();
        m.add_slab(&spec([[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 3.0], [0.0, 3.0, 3.0]], 0.5));
        // a slab with a skewed side (the façade 0.3 off over 3 m)
        m.add_slab(&spec([[0.0, 3.0, 3.0], [4.0, 3.0, 3.0], [4.0, 3.0, 6.0], [-0.3, 3.0, 6.0]], 0.5));
        let area = 12.0 + 4.15 * 3.0;
        // tributary areas over the whole outline (the skewed strip too)
        m.generate_slab_loads(2, 3, false);
        let g = state_total(&m, 2);
        assert!((g + 150.0 * area).abs() < 1e-6, "grillage load {g} (area {area})");
        let (f, rep) = m.with_slab_model(SlabModel::Fem);
        assert!(rep.iter().all(|r| r.plates > 0), "{rep:?}");
        assert_eq!(hanging_nodes(&f), 0);
        let a: f64 = (0..f.plates.len()).map(|i| crate::fem::plate_area(&f, i)).sum();
        assert!((a - area).abs() < 1e-9, "plate area {a}");
        assert!((state_total(&f, 2) + 150.0 * area).abs() < 1e-6);
        // rectangles away from the skewed side, a few triangles along it
        assert_eq!(rep[0].triangles, 0);
        assert!(rep[1].triangles <= 12, "{rep:?}");
    }

    #[test]
    fn inclined_flight_gets_rectangles() {
        let mut m = Model::default();
        m.add_slab(&spec([[0.0, 3.0, 0.0], [3.0, 1.5, 0.0], [3.0, 1.5, 1.2], [0.0, 3.0, 1.2]], 0.4));
        let (f, rep) = m.with_slab_model(SlabModel::Fem);
        assert!(rep[0].plates > 0 && rep[0].triangles == 0, "{rep:?}");
        let area = 1.2 * (9.0f64 + 2.25).sqrt();
        let a: f64 = (0..f.plates.len()).map(|i| crate::fem::plate_area(&f, i)).sum();
        assert!((a - area).abs() < 1e-9, "plate area {a} vs {area}");
        assert!((state_total(&f, 2) - state_total(&m, 2)).abs() < 1e-6);
        assert_eq!(hanging_nodes(&f), 0);
    }

    #[test]
    fn vertical_slabs_of_a_shaft() {
        let mut m = Model::default();
        // three sides of a shaft, sharing their vertical edges
        m.add_slab(&spec([[7.1, 0.0, 8.84], [8.45, 0.0, 8.84], [8.45, 3.05, 8.84], [7.1, 3.05, 8.84]], 0.5));
        m.add_slab(&spec([[7.1, 0.0, 8.84], [7.1, 0.0, 10.54], [7.1, 3.05, 10.54], [7.1, 3.05, 8.84]], 0.5));
        m.add_slab(&spec([[8.45, 0.0, 8.84], [8.45, 0.0, 10.54], [8.45, 3.05, 10.54], [8.45, 3.05, 8.84]], 0.5));
        let (f, rep) = m.with_slab_model(SlabModel::Fem);
        for (si, s) in f.slabs.iter().enumerate() {
            let a: f64 = (0..f.plates.len()).filter(|&i| f.plates[i].slab == s.handle).map(|i| crate::fem::plate_area(&f, i)).sum();
            let want = m.slab_area(&m.slabs[si]).unwrap();
            assert!((a - want).abs() < 1e-9, "slab {si}: plates {a} slab {want} {:?}", rep[si]);
        }
        assert_eq!(hanging_nodes(&f), 0);
    }
}
