//! Slabs as finite elements (not in Gambas): conversion of a slab's
//! grillage into 4-node shell elements on the same grid, and the area loads
//! used to compare both models with exactly the same loading.

use crate::loads::KIND_SLAB;

use crate::materials::MaterialLibrary;
use crate::model::*;
use crate::units::UnitFactors;
use std::collections::{HashMap, HashSet};

/// What [`Model::slabs_to_plates`] did for one slab.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlabFem {
    pub slab: String,
    pub plates: usize,
    /// Cells that were not quadrilaterals, split into triangles.
    pub triangles: usize,
    pub bars_removed: usize,
    /// Loads of the removed slab bars put on their nodes / not movable
    /// (temperature).
    pub loads_moved: usize,
    pub loads_dropped: usize,
    /// Own mesh only (in the first report): nodes moved onto mesh lines
    /// and the largest move.
    pub snapped: usize,
    pub snap_max: f64,
    /// Own mesh only: loads of removed nodes that fell on no plate.
    pub node_loads_lost: usize,
}

/// How slabs are calculated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlabModel {
    /// The grillage as it is in the file.
    #[default]
    File,
    /// The same grid with Hambly's properties and continuous edges.
    Hambly,
    /// Shell finite elements on the grid's nodes.
    Fem,
}

impl SlabModel {
    pub const ALL: [SlabModel; 3] = [SlabModel::File, SlabModel::Hambly, SlabModel::Fem];

    pub fn name(self) -> &'static str {
        match self {
            SlabModel::File => "archivo",
            SlabModel::Hambly => "hambly",
            SlabModel::Fem => "mef",
        }
    }

    pub fn parse(s: &str) -> Option<SlabModel> {
        match s.to_lowercase().as_str() {
            "archivo" | "file" | "grillage" => Some(SlabModel::File),
            "hambly" => Some(SlabModel::Hambly),
            "mef" | "fem" | "plates" | "placas" => Some(SlabModel::Fem),
            _ => None,
        }
    }
}

impl Model {
    /// The model to calculate with the chosen slab model. `File`: a copy;
    /// `Hambly`: slab bars with Hambly's sections, no edge hinges (loads
    /// unchanged); `Fem`: slabs as shell elements, the loads of the slab
    /// bars put on the plates (see [`Model::mesh_slabs`]).
    pub fn with_slab_model(&self, kind: SlabModel) -> (Model, Vec<SlabFem>) {
        match kind {
            SlabModel::File => (self.clone(), Vec::new()),
            SlabModel::Hambly => (self.hambly(), Vec::new()),
            SlabModel::Fem => {
                let mut m = self.clone();
                let r = m.mesh_slabs();
                (m, r)
            }
        }
    }

    /// The grillage of `m` with Hambly's slab bar properties: a strip of width
    /// b (twice the bar's tributary width) and thickness t has I = b t³/12 and
    /// torsion J = b t³/6, so that the grillage twists like a plate; and,
    /// like the plates, continuous with its edge beams (no hinges).
    pub fn hambly(&self) -> Model {
        let m = self;
        let mut out = m.clone();
        let members = m.slab_members(false);
        let ends = m.bar_ends_xyz();
        for (si, mem) in members.iter().enumerate() {
            if mem.is_empty() {
                continue;
            }
            let t = m.slabs[si].d;
            let frame = m.bars_in_slab(si, mem, &ends);
            let widths = m.tributary_widths(&frame, m.slab_normal(si));
            let w: HashMap<usize, f64> = frame.iter().copied().zip(widths).collect();
            for &bi in mem {
                if m.bars[bi].kind != KIND_SLAB {
                    continue;
                }
                let b = 2.0 * w.get(&bi).copied().unwrap_or(0.0);
                if b <= 0.0 || t <= 0.0 {
                    continue;
                }
                let name = format!("H{b:.4}x{t:.3}");
                let idx = match out.sections.iter().position(|s| s.name == name) {
                    Some(i) => i,
                    None => out.add_section(Section {
                        name,
                        kind: "G-Rectangular".into(),
                        a: b,
                        b: t,
                        area: b * t,
                        iz: b * t.powi(3) / 12.0,
                        iy: t * b.powi(3) / 12.0,
                        ip: b * t.powi(3) / 6.0,
                        wy: b * b * t / 6.0,
                        wz: b * t * t / 6.0,
                        ..Default::default()
                    }),
                };
                out.bars[bi].section = Some(idx);
                out.bars[bi].releases = 0;
            }
        }
        out
    }

    /// Every slab's grillage becomes shell elements on the same nodes: one
    /// quadrilateral per grid cell (cells with a T-junction or other
    /// shapes are split into triangles, a quad with its last node
    /// repeated). The slab's bars are removed; beams on its edges stay.
    /// Elements face up (+Y) when the slab is horizontal-ish.
    pub fn slabs_to_plates(&mut self) -> Vec<SlabFem> {
        let members = self.slab_members(false);
        let ends = self.bar_ends_xyz();
        let mut remove: HashSet<usize> = HashSet::new();
        let mut out = Vec::new();
        let mut new_plates = Vec::new();
        let mut counter = self.plates.len();
        for (si, mem) in members.iter().enumerate() {
            let slab = &self.slabs[si];
            let mut rep = SlabFem { slab: if slab.name.trim().is_empty() { format!("#{}", si + 1) } else { slab.name.clone() }, ..Default::default() };
            if mem.is_empty() {
                out.push(rep);
                continue;
            }
            let frame = self.bars_in_slab(si, mem, &ends);
            let mut normal = self.slab_normal(si);
            if normal[1] < 0.0 {
                normal = normal.map(|c| -c);
            }
            let normal = normal;
            for face in self.planar_faces(&frame, normal) {
                let h = |k: usize| self.nodes[face[k]].handle.clone();
                let xyz = |k: usize| [self.nodes[face[k]].x, self.nodes[face[k]].y, self.nodes[face[k]].z];
                let convex_quad = face.len() == 4 && (0..4).all(|k| dot(cross(sub(xyz((k + 1) % 4), xyz(k)), sub(xyz((k + 2) % 4), xyz((k + 1) % 4))), normal) > 1e-12);
                let quads: Vec<[String; 4]> = if convex_quad {
                    vec![[h(0), h(1), h(2), h(3)]]
                } else {
                    let pts: Vec<[f64; 3]> = (0..face.len()).map(xyz).collect();
                    let tris = ear_clip(&pts, normal);
                    rep.triangles += tris.len();
                    tris.into_iter().map(|[a, b, c]| [h(a), h(b), h(c), h(c)]).collect()
                };
                for nodes in quads {
                    counter += 1;
                    new_plates.push(Plate {
                        handle: format!("P{counter}"),
                        nodes,
                        thickness: slab.d,
                        material: slab.material.clone(),
                        slab: slab.handle.clone(),
                        loads: Vec::new(),
                    });
                    rep.plates += 1;
                }
            }
            // the loads of the removed bars go to their nodes (lever rule), so
            // every load state keeps its total and its position along each
            // bar; a bar claimed by two slabs (overlapping outlines) once
            for &b in mem {
                if self.bars[b].kind != KIND_SLAB || !remove.insert(b) {
                    continue;
                }
                rep.bars_removed += 1;
                let Some((pa, pb)) = ends[b] else { continue };
                let (ni, nf) = (self.bars[b].ni.clone(), self.bars[b].nf.clone());
                for c in self.bars[b].loads.clone() {
                    match bar_load_resultant(pa, pb, &c) {
                        Some((f, t)) => {
                            for (h, w) in [(&ni, 1.0 - t), (&nf, t)] {
                                if let Some(n) = self.nodes.iter_mut().find(|n| &n.handle == h) {
                                    n.loads.push(NodeLoad { fx: f[0] * w, fy: f[1] * w, fz: f[2] * w, state: c.state, ..Default::default() });
                                }
                            }
                            rep.loads_moved += 1;
                        }
                        None => rep.loads_dropped += 1,
                    }
                }
            }
            out.push(rep);
        }
        let mut k = 0;
        self.bars.retain(|_| {
            let keep = !remove.contains(&k);
            k += 1;
            keep
        });
        self.plates.extend(new_plates);
        self.refresh_totals();
        out
    }

    /// Loads for comparing slab models, the same for a grillage and for
    /// plates: state `states[0]` self-weight (bars that are not slab bars
    /// by their section, slabs as d × density × lightening per area),
    /// `states[1]` the slabs' g, `states[2]` their p. On a grillage the area
    /// loads go to its bars by tributary area (as `generate_slab_loads`);
    /// on plates as area loads. Clears those states first. Returns the
    /// total vertical load of each state (positive down).
    pub fn comparison_loads(&mut self, lib: &MaterialLibrary, f: &UnitFactors, states: [i32; 3]) -> [f64; 3] {
        for s in states {
            self.clear_state(s);
            for p in &mut self.plates {
                p.loads.retain(|c| c.state != s);
            }
        }
        let members = self.slab_members(false);
        let in_slab: HashSet<usize> = members.iter().flatten().copied().collect();
        let ends = self.bar_ends_xyz();
        let len = |e: &Option<([f64; 3], [f64; 3])>| e.map_or(0.0, |(a, b)| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt());
        let mut total = [0.0; 3];
        // self-weight of beams, columns, walls
        for i in 0..self.bars.len() {
            if in_slab.contains(&i) || self.bars[i].kind == KIND_SLAB {
                continue;
            }
            let Some(sec) = self.section(self.bars[i].section) else { continue };
            let q = sec.area * lib.resolve(&self.bars[i].material).density * f.factor_den;
            total[0] += q * len(&ends[i]);
            self.bars[i].loads.push(BarLoad { kind: 22, py: -q, state: states[0], ..Default::default() });
        }
        let by_slab: HashMap<&str, Vec<usize>> = self.plates.iter().enumerate().fold(HashMap::new(), |mut m, (i, p)| {
            m.entry(p.slab.as_str()).or_default().push(i);
            m
        });
        let by_slab: HashMap<String, Vec<usize>> = by_slab.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        for si in 0..self.slabs.len() {
            let s = self.slabs[si].clone();
            let light = if s.lightening > 0.0 && s.lightening <= 1.0 { s.lightening } else { 1.0 };
            let qs = [s.d * lib.resolve(&s.material).density * f.factor_den * light, s.g, s.p];
            if let Some(ps) = by_slab.get(&s.handle) {
                for &pi in ps {
                    let a = plate_area(self, pi);
                    for k in 0..3 {
                        if qs[k] != 0.0 {
                            self.plates[pi].loads.push(PlateLoad { qy: -qs[k], state: states[k], ..Default::default() });
                            total[k] += qs[k] * a;
                        }
                    }
                }
            } else if !members[si].is_empty() {
                let frame = self.bars_in_slab(si, &members[si], &ends);
                let widths = self.tributary_widths(&frame, self.slab_normal(si));
                for (&b, &w) in frame.iter().zip(&widths) {
                    if w <= 0.0 {
                        continue;
                    }
                    for k in 0..3 {
                        if qs[k] != 0.0 {
                            self.bars[b].loads.push(BarLoad { kind: 22, py: -qs[k] * w, state: states[k], ..Default::default() });
                            total[k] += qs[k] * w * len(&ends[b]);
                        }
                    }
                }
            }
        }
        self.refresh_totals();
        total
    }
}

/// Resultant of a bar load (global force) and where it acts (0..1 from
/// the start node), with the load types of `clc.GenVecAccBar`: 1 point,
/// 2 uniform, 3 partial uniform, 5 triangular (peak at the start), 6
/// triangular (peak at the end); +20: global components. Temperature (4):
/// None.
pub fn bar_load_resultant(pa: [f64; 3], pb: [f64; 3], c: &BarLoad) -> Option<([f64; 3], f64)> {
    let d = sub(pb, pa);
    let l = dot(d, d).sqrt();
    if l <= 0.0 {
        return None;
    }
    let (k, x) = match c.kind % 20 {
        1 => (1.0, c.a),
        2 => (l, l / 2.0),
        3 => (c.b, c.a + c.b / 2.0),
        5 => (l / 2.0, l / 3.0),
        6 => (l / 2.0, 2.0 * l / 3.0),
        _ => return None,
    };
    let g = if c.kind > 20 {
        [c.px, c.py, c.pz]
    } else {
        // local axes of estru3D: x along the bar, y up in its vertical plane
        let ex = d.map(|v| v / l);
        let ey = if ex[1].abs() > 0.999 {
            [-ex[1].signum(), 0.0, 0.0]
        } else {
            let up = sub([0.0, 1.0, 0.0], ex.map(|v| v * ex[1]));
            let n = dot(up, up).sqrt();
            up.map(|v| v / n)
        };
        let ez = cross(ex, ey);
        [0, 1, 2].map(|q| ex[q] * c.px + ey[q] * c.py + ez[q] * c.pz)
    };
    Some((g.map(|v| v * k), (x / l).clamp(0.0, 1.0)))
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(u: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

/// Triangles of a simple polygon (counter-clockwise about `normal`) by ear
/// clipping; nodes in the middle of a side (T-junctions) are kept as
/// vertices but never make a zero-area triangle.
fn ear_clip(pts: &[[f64; 3]], normal: [f64; 3]) -> Vec<[usize; 3]> {
    let area2 = |a: usize, b: usize, c: usize| dot(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])), normal);
    let scale: f64 = (1..pts.len()).map(|k| dot(sub(pts[k], pts[0]), sub(pts[k], pts[0]))).fold(0.0, f64::max);
    let eps = 1e-10 * scale.max(1e-30);
    let inside = |p: usize, a: usize, b: usize, c: usize| area2(a, b, p) >= -eps && area2(b, c, p) >= -eps && area2(c, a, p) >= -eps;
    let mut poly: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::new();
    while poly.len() > 3 {
        let n = poly.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            area2(a, b, c) > eps && poly.iter().all(|&q| q == a || q == b || q == c || !inside(q, a, b, c))
        });
        match ear {
            Some(i) => {
                out.push([poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]]);
                poly.remove(i);
            }
            None => break,
        }
    }
    if poly.len() == 3 && area2(poly[0], poly[1], poly[2]) > eps {
        out.push([poly[0], poly[1], poly[2]]);
    }
    out
}

/// Area of a plate (two triangles; a repeated node makes one vanish).
pub fn plate_area(m: &Model, pi: usize) -> f64 {
    let p = &m.plates[pi];
    let xyz: Vec<[f64; 3]> = p.nodes.iter().map(|h| m.node(h).map_or([0.0; 3], |n| [n.x, n.y, n.z])).collect();
    let tri = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / 2.0
    };
    tri(xyz[0], xyz[1], xyz[2]) + tri(xyz[0], xyz[2], xyz[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::SlabSpec;

    #[test]
    fn fem_keeps_every_load() {
        let mut m = Model::default();
        m.add_slab(&SlabSpec {
            corners: [[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 3.0], [0.0, 3.0, 3.0]],
            spacing: 0.5,
            thickness: 0.12,
            material: "Hormigon_H21".into(),
            lightening: 1.0,
            g: 150.0,
            g_state: 2,
            p: 200.0,
            p_state: 3,
        });
        // a local point load and a partial load too
        m.bars[0].loads.push(BarLoad { kind: 1, py: -100.0, a: 0.1, state: 4, ..Default::default() });
        m.bars[1].loads.push(BarLoad { kind: 3, py: -40.0, a: 0.1, b: 0.2, state: 4, ..Default::default() });
        let (f, rep) = m.with_slab_model(SlabModel::Fem);
        assert_eq!(rep[0].loads_dropped, 0);
        let total = |s: i32| -> f64 { f.nodes.iter().flat_map(|n| n.loads.iter()).filter(|c| c.state == s).map(|c| c.fy).sum() };
        assert!((total(2) + 150.0 * 12.0).abs() < 1e-9, "{}", total(2));
        assert!((total(3) + 200.0 * 12.0).abs() < 1e-9);
        assert!((total(4) + 100.0 + 40.0 * 0.2).abs() < 1e-9);
        let (h, _) = m.with_slab_model(SlabModel::Hambly);
        assert_eq!(h.bars.len(), m.bars.len());
        assert!(h.bars.iter().all(|b| b.releases == 0));
    }

    #[test]
    fn ear_clipping_with_t_junction() {
        // a 2 x 1 rectangle with a node in the middle of its bottom side
        let pts = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, -1.0], [0.0, 0.0, -1.0]];
        let n = [0.0, 1.0, 0.0];
        let t = ear_clip(&pts, n);
        assert_eq!(t.len(), 3);
        let area: f64 = t.iter().map(|&[a, b, c]| dot(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])), n) / 2.0).sum();
        assert!((area - 2.0).abs() < 1e-12, "{t:?}");
        assert!(t.iter().all(|&[a, b, c]| dot(cross(sub(pts[b], pts[a]), sub(pts[c], pts[a])), n) > 1e-9));
    }

    #[test]
    fn grillage_to_plates_same_load() {
        let mut m = Model::default();
        m.add_slab(&SlabSpec {
            corners: [[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 3.0], [0.0, 3.0, 3.0]],
            spacing: 0.5,
            thickness: 0.12,
            material: "Hormigon_H21".into(),
            lightening: 1.0,
            g: 150.0,
            g_state: 2,
            p: 200.0,
            p_state: 3,
        });
        let lib = MaterialLibrary::builtin();
        let f = UnitFactors::from_units(&m.units);
        let mut grid = m.clone();
        let tg = grid.comparison_loads(&lib, &f, [1, 2, 3]);
        let rep = m.slabs_to_plates();
        assert_eq!(rep[0].plates, 8 * 6);
        assert_eq!(rep[0].triangles, 0);
        assert!(m.bars.is_empty());
        let tp = m.comparison_loads(&lib, &f, [1, 2, 3]);
        let area = 12.0;
        for k in 0..3 {
            assert!((tg[k] - tp[k]).abs() < 1e-9 * tp[k], "{tg:?} {tp:?}");
        }
        assert!((tp[0] - 0.12 * 2400.0 * area).abs() < 1e-6 && (tp[1] - 150.0 * area).abs() < 1e-9);
        // every plate faces up
        for p in &m.plates {
            let c: Vec<[f64; 3]> = p.nodes.iter().map(|h| m.node(h).map(|n| [n.x, n.y, n.z]).unwrap()).collect();
            let (d1, d2) = ([c[2][0] - c[0][0], 0.0, c[2][2] - c[0][2]], [c[3][0] - c[1][0], 0.0, c[3][2] - c[1][2]]);
            assert!(d1[2] * d2[0] - d1[0] * d2[2] > 0.0);
        }
    }
}
