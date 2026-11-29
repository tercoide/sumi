//! Slabs given as regions (not in Gambas): a program that knows its slabs' outlines (sumi-designer) hands them
//! here with their holes and area loads, and they are meshed into shell elements without any grillage.
//!
//! Every level region of one height is a floor, meshed on one set of grid lines shared by all its regions:
//! * hard lines through the corners of the regions and of their holes, and through the nodes already on the
//!   floor inside a region (columns, beam ends, walls), so the mesh meets them;
//! * soft lines in between, each gap split evenly at the floor's spacing (the smallest of its regions').
//!
//! Each grid cell is clipped to each region's outline (convex): a cell wholly inside is a rectangle, one cut by a
//! skewed side a quad or triangles. A piece whose centroid falls in a hole is left out, so a hole whose sides
//! run along the lines is exact. Nodes are shared by position, so neighbouring regions conform; the bars on the
//! floor are split at the new nodes; every plate carries its region's area loads.
//!
//! Regions that are not level (stair flights, walls) are not meshed here yet: they come back in the report.

use crate::model::*;
use std::collections::HashMap;

const TOL: f64 = 5e-4;
/// Pieces smaller than this are left out, m2
const MIN_AREA: f64 = 1e-6;

/// A slab as an outline with holes, its thickness and material, and its loads per unit area.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Region {
    /// What its plates name as their slab (`Plate.slab`)
    pub handle: String,
    /// Planar and convex, either winding
    pub outline: Vec<[f64; 3]>,
    pub holes: Vec<Vec<[f64; 3]>>,
    pub thickness: f64,
    pub material: String,
    /// Force per unit area in global axes, per state (gravity: qy < 0)
    pub loads: Vec<PlateLoad>,
    /// The elements' target size, m
    pub spacing: f64,
}

/// What [`Model::mesh_regions`] did with one region.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegionReport {
    pub handle: String,
    pub plates: usize,
    /// Of those, triangles (cells cut by a skewed side)
    pub triangles: usize,
    /// The area of its plates, m2
    pub area: f64,
    /// Why it was not meshed ("" if it was)
    pub skipped: String,
}

fn plan(p: &[f64; 3]) -> [f64; 2] {
    [p[0], p[2]]
}

fn area2(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0
}

fn inside(f: &[[f64; 2]], x: f64, z: f64) -> bool {
    let mut b = false;
    let mut j = f.len() - 1;
    for i in 0..f.len() {
        if (f[i][1] > z) != (f[j][1] > z) && x < (f[j][0] - f[i][0]) * (z - f[i][1]) / (f[j][1] - f[i][1]) + f[i][0] {
            b = !b;
        }
        j = i;
    }
    b
}

/// Inside or on the boundary of a counterclockwise convex polygon
fn in_convex(f: &[[f64; 2]], x: f64, z: f64) -> bool {
    let n = f.len();
    (0..n).all(|i| {
        let (a, b) = (f[i], f[(i + 1) % n]);
        let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-12);
        ((b[0] - a[0]) * (z - a[1]) - (b[1] - a[1]) * (x - a[0])) / l >= -TOL
    })
}

fn is_convex(f: &[[f64; 2]]) -> bool {
    let n = f.len();
    (0..n).all(|i| {
        let (a, b, c) = (f[i], f[(i + 1) % n], f[(i + 2) % n]);
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) >= -1e-9
    })
}

/// The part of polygon `p` on the left of every edge of the counterclockwise convex `clip` (Sutherland-Hodgman)
fn clip(p: Vec<[f64; 2]>, clip: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = p;
    let n = clip.len();
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let side = |q: [f64; 2]| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
        let inp = std::mem::take(&mut out);
        for k in 0..inp.len() {
            let (cur, prev) = (inp[k], inp[(k + inp.len() - 1) % inp.len()]);
            let (sc, sp) = (side(cur), side(prev));
            if sc >= 0.0 {
                if sp < 0.0 {
                    let t = sp / (sp - sc);
                    out.push([prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t]);
                }
                out.push(cur);
            } else if sp >= 0.0 {
                let t = sp / (sp - sc);
                out.push([prev[0] + (cur[0] - prev[0]) * t, prev[1] + (cur[1] - prev[1]) * t]);
            }
        }
    }
    out
}

/// Sorted, without values closer than TOL
fn dedup(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < TOL);
    v
}

/// The hard lines and, in each gap, evenly spaced lines at most `spacing` apart
fn lines(hard: Vec<f64>, spacing: f64) -> Vec<f64> {
    let h = dedup(hard);
    let mut out = Vec::new();
    for w in h.windows(2) {
        let n = (((w[1] - w[0]) / spacing - 1e-9).ceil() as usize).max(1);
        for k in 0..n {
            out.push(w[0] + (w[1] - w[0]) * k as f64 / n as f64);
        }
    }
    if let Some(&l) = h.last() {
        out.push(l);
    }
    out
}

impl Model {
    /// Meshes the regions into shell elements (see the module documentation): one report per region.
    pub fn mesh_regions(&mut self, regions: &[Region]) -> Vec<RegionReport> {
        let mut reports: Vec<RegionReport> = regions.iter().map(|r| RegionReport { handle: r.handle.clone(), ..Default::default() }).collect();
        // floors: the level regions of each height
        let mut floors: Vec<(f64, Vec<usize>)> = Vec::new();
        for (i, r) in regions.iter().enumerate() {
            if r.outline.len() < 3 {
                reports[i].skipped = "fewer than three corners".into();
                continue;
            }
            let y = r.outline[0][1];
            if r.outline.iter().any(|p| (p[1] - y).abs() > TOL) {
                reports[i].skipped = "not level: not meshed as regions yet".into();
                continue;
            }
            match floors.iter_mut().find(|f| (f.0 - y).abs() < TOL) {
                Some(f) => f.1.push(i),
                None => floors.push((y, vec![i])),
            }
        }
        let mut used = self.handles_in_use();
        used.extend(self.plates.iter().map(|p| p.handle.clone()));
        let mut counter = used.len() as u64;
        let mut next = |used: &mut std::collections::HashSet<String>, prefix: &str| loop {
            counter += 1;
            let h = format!("{prefix}{counter:X}");
            if used.insert(h.clone()) {
                return h;
            }
        };
        let mut created: Vec<String> = Vec::new();
        for (y, list) in floors {
            // each region in plan, counterclockwise; its holes
            let mut outs: Vec<Vec<[f64; 2]>> = Vec::new();
            let mut holes: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
            let mut ok: Vec<usize> = Vec::new();
            for &i in &list {
                let mut f: Vec<[f64; 2]> = regions[i].outline.iter().map(plan).collect();
                if area2(&f) < 0.0 {
                    f.reverse();
                }
                if !is_convex(&f) {
                    reports[i].skipped = "not convex".into();
                    continue;
                }
                ok.push(i);
                outs.push(f);
                holes.push(regions[i].holes.iter().map(|h| h.iter().map(plan).collect()).collect());
            }
            if ok.is_empty() {
                continue;
            }
            // the grid lines
            let in_any = |x: f64, z: f64| outs.iter().any(|f| in_convex(f, x, z));
            let (mut hx, mut hz) = (Vec::new(), Vec::new());
            for (f, hs) in outs.iter().zip(&holes) {
                for p in f.iter().chain(hs.iter().flatten()) {
                    hx.push(p[0]);
                    hz.push(p[1]);
                }
            }
            for n in &self.nodes {
                if (n.y - y).abs() < TOL && in_any(n.x, n.z) {
                    hx.push(n.x);
                    hz.push(n.z);
                }
            }
            let spacing = ok.iter().map(|&i| regions[i].spacing).filter(|s| *s > 0.0).fold(f64::MAX, f64::min);
            let spacing = if spacing == f64::MAX { 1.0 } else { spacing };
            let (lx, lz) = (lines(hx, spacing), lines(hz, spacing));
            // the floor's nodes by position, the existing ones first
            let key = |x: f64, z: f64| ((x / TOL).round() as i64, (z / TOL).round() as i64);
            let mut at: HashMap<(i64, i64), String> = HashMap::new();
            for n in &self.nodes {
                if (n.y - y).abs() < TOL {
                    at.entry(key(n.x, n.z)).or_insert_with(|| n.handle.clone());
                }
            }
            for (k, &ri) in ok.iter().enumerate() {
                let r = &regions[ri];
                let f = &outs[k];
                let (x0, x1) = f.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
                let (z0, z1) = f.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
                let xs: Vec<f64> = lx.iter().copied().filter(|&x| x >= x0 - TOL && x <= x1 + TOL).collect();
                let zs: Vec<f64> = lz.iter().copied().filter(|&z| z >= z0 - TOL && z <= z1 + TOL).collect();
                for j in 0..zs.len().saturating_sub(1) {
                    for i in 0..xs.len().saturating_sub(1) {
                        let cell = vec![[xs[i], zs[j]], [xs[i + 1], zs[j]], [xs[i + 1], zs[j + 1]], [xs[i], zs[j + 1]]];
                        let mut piece = clip(cell, f);
                        piece.dedup_by(|a, b| (a[0] - b[0]).abs() < TOL && (a[1] - b[1]).abs() < TOL);
                        while piece.len() > 1 && {
                            let (a, b) = (piece[0], piece[piece.len() - 1]);
                            (a[0] - b[0]).abs() < TOL && (a[1] - b[1]).abs() < TOL
                        } {
                            piece.pop();
                        }
                        // the corners where nothing turns (a cell's corner on a side) are not nodes
                        let mut p: Vec<[f64; 2]> = Vec::new();
                        for q in 0..piece.len() {
                            let (a, b, c) = (piece[(q + piece.len() - 1) % piece.len()], piece[q], piece[(q + 1) % piece.len()]);
                            let cr = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
                            let l = ((b[0] - a[0]).hypot(b[1] - a[1])) * ((c[0] - b[0]).hypot(c[1] - b[1]));
                            if l > 0.0 && cr.abs() / l > 1e-9 {
                                p.push(b);
                            }
                        }
                        if p.len() < 3 || area2(&p) < MIN_AREA {
                            continue;
                        }
                        let c = p.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]).map(|v| v / p.len() as f64);
                        if holes[k].iter().any(|h| inside(h, c[0], c[1])) {
                            continue;
                        }
                        let ids: Vec<String> = p
                            .iter()
                            .map(|q| {
                                at.entry(key(q[0], q[1]))
                                    .or_insert_with(|| {
                                        let h = next(&mut used, "");
                                        self.nodes.push(Node { handle: h.clone(), x: q[0], y, z: q[1], support: None, loads: Vec::new() });
                                        created.push(h.clone());
                                        h
                                    })
                                    .clone()
                            })
                            .collect();
                        // counterclockwise in (x, z) is clockwise seen from +Y: reversed, the normal points up
                        let ids: Vec<String> = ids.into_iter().rev().collect();
                        let mut add = |nodes: [String; 4], area: f64, tri: bool| {
                            let h = next(&mut used, "P");
                            self.plates.push(Plate { handle: h, nodes, thickness: r.thickness, material: r.material.clone(), slab: r.handle.clone(), loads: r.loads.clone() });
                            reports[ri].plates += 1;
                            reports[ri].triangles += tri as usize;
                            reports[ri].area += area;
                        };
                        let pts: Vec<[f64; 2]> = p.iter().rev().copied().collect();
                        let tri_area = |a: usize, b: usize, c: usize| area2(&[pts[a], pts[b], pts[c]]).abs();
                        // a quad or triangle as it is; more corners: quads from the first, a triangle to end
                        let mut s = 1;
                        while s + 1 < ids.len() {
                            if s + 2 < ids.len() {
                                let a = tri_area(0, s, s + 1) + tri_area(0, s + 1, s + 2);
                                add([ids[0].clone(), ids[s].clone(), ids[s + 1].clone(), ids[s + 2].clone()], a, false);
                                s += 2;
                            } else {
                                add([ids[0].clone(), ids[s].clone(), ids[s + 1].clone(), ids[s + 1].clone()], tri_area(0, s, s + 1), true);
                                s += 1;
                            }
                        }
                    }
                }
            }
        }
        self.split_bars_at_nodes(&created);
        self.refresh_totals();
        reports
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, z0: f64, x1: f64, z1: f64, y: f64) -> Vec<[f64; 3]> {
        vec![[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]]
    }

    fn region(handle: &str, outline: Vec<[f64; 3]>, holes: Vec<Vec<[f64; 3]>>, spacing: f64) -> Region {
        Region {
            handle: handle.into(),
            outline,
            holes,
            thickness: 0.12,
            material: "H21".into(),
            loads: vec![PlateLoad { qy: -5.0, state: 2, ..Default::default() }],
            spacing,
        }
    }

    fn pos(m: &Model, h: &str) -> [f64; 3] {
        let n = m.node(h).unwrap();
        [n.x, n.y, n.z]
    }

    /// The plates' area (triangles have their last node repeated)
    fn plate_area(m: &Model, p: &Plate) -> f64 {
        let c: Vec<[f64; 2]> = p.nodes.iter().map(|h| pos(m, h)).map(|q| [q[0], q[2]]).collect();
        let c = if p.nodes[3] == p.nodes[2] { c[..3].to_vec() } else { c };
        area2(&c).abs()
    }

    fn total_load(m: &Model, state: i32) -> f64 {
        m.plates.iter().map(|p| plate_area(m, p) * p.loads.iter().filter(|l| l.state == state).map(|l| l.qy).sum::<f64>()).sum()
    }

    /// Edges used by one plate only, inside the floor's outline: a node on another plate's side
    fn hanging_nodes(m: &Model) -> usize {
        let mut count: HashMap<(String, String), usize> = HashMap::new();
        for p in &m.plates {
            let n = if p.nodes[3] == p.nodes[2] { 3 } else { 4 };
            for k in 0..n {
                let (a, b) = (p.nodes[k].clone(), p.nodes[(k + 1) % n].clone());
                *count.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
        // a hanging node: a node lying inside another edge
        let edges: Vec<&(String, String)> = count.keys().collect();
        let nodes: std::collections::HashSet<&String> = m.plates.iter().flat_map(|p| p.nodes.iter()).collect();
        let mut n = 0;
        for e in &edges {
            let (a, b) = (pos(m, &e.0), pos(m, &e.1));
            for h in &nodes {
                if **h == e.0 || **h == e.1 {
                    continue;
                }
                let q = pos(m, h);
                let d = [b[0] - a[0], b[2] - a[2]];
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = ((q[0] - a[0]) * d[0] + (q[2] - a[2]) * d[1]) / l2;
                let off = ((q[0] - a[0]) - t * d[0]).hypot((q[2] - a[2]) - t * d[1]);
                if t > 1e-6 && t < 1.0 - 1e-6 && off < 1e-6 && (q[1] - a[1]).abs() < 1e-9 {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn a_slab_with_a_duct_hole() {
        let mut m = Model::default();
        let r = region("S1", rect(0.0, 0.0, 6.0, 4.0, 3.0), vec![rect(2.0, 1.5, 2.6, 1.9, 3.0)], 0.5);
        let rep = m.mesh_regions(&[r]);
        assert!(rep[0].skipped.is_empty());
        let net = 24.0 - 0.6 * 0.4;
        assert!((rep[0].area - net).abs() < 1e-9, "{}", rep[0].area);
        assert!((total_load(&m, 2) + 5.0 * net).abs() < 1e-9);
        // no plate over the hole
        for p in &m.plates {
            let c = p.nodes.iter().map(|h| pos(&m, h)).fold([0.0; 3], |a, q| [a[0] + q[0] / 4.0, 0.0, a[2] + q[2] / 4.0]);
            assert!(!(c[0] > 2.0 && c[0] < 2.6 && c[2] > 1.5 && c[2] < 1.9));
        }
        assert_eq!(rep[0].triangles, 0);
        assert_eq!(hanging_nodes(&m), 0);
        // the plates' normals point up
        for p in &m.plates {
            let c: Vec<[f64; 3]> = p.nodes.iter().map(|h| pos(&m, h)).collect();
            let (d1, d2) = ([c[2][0] - c[0][0], c[2][2] - c[0][2]], [c[3][0] - c[1][0], c[3][2] - c[1][2]]);
            // y of (d1 x d2) with d = (x, 0, z): z1 x2 - x1 z2
            assert!(d1[1] * d2[0] - d1[0] * d2[1] > 0.0);
        }
    }

    #[test]
    fn neighbours_on_different_spacing_conform() {
        let mut m = Model::default();
        let a = region("A", rect(0.0, 0.0, 5.0, 4.0, 3.0), vec![], 0.5);
        let b = region("B", rect(5.0, 0.0, 8.0, 4.0, 3.0), vec![], 0.7);
        let rep = m.mesh_regions(&[a, b]);
        assert!((rep[0].area - 20.0).abs() < 1e-9 && (rep[1].area - 12.0).abs() < 1e-9);
        assert_eq!(hanging_nodes(&m), 0);
    }

    #[test]
    fn a_skewed_side_keeps_its_area() {
        let mut m = Model::default();
        let y = 3.0;
        let a = region("A", vec![[0.0, y, 0.0], [4.0, y, 0.0], [5.3, y, 3.7], [0.0, y, 3.7]], vec![], 0.5);
        // its neighbour across the skewed side
        let b = region("B", vec![[4.0, y, 0.0], [8.0, y, 0.0], [8.0, y, 3.7], [5.3, y, 3.7]], vec![], 0.5);
        let rep = m.mesh_regions(&[a, b]);
        let qa = (4.0 + 5.3) / 2.0 * 3.7;
        assert!((rep[0].area - qa).abs() < 1e-9, "{}", rep[0].area);
        assert!((rep[1].area - (8.0 * 3.7 - qa)).abs() < 1e-9);
        assert!(rep[0].triangles > 0);
        assert_eq!(hanging_nodes(&m), 0);
    }

    #[test]
    fn beams_on_the_floor_are_split_and_columns_met() {
        let mut m = Model::default();
        for (h, x, z) in [("1", 0.0, 0.0), ("2", 6.0, 0.0), ("3", 3.3, 2.1)] {
            m.nodes.push(Node { handle: h.into(), x, y: 3.0, z, ..Default::default() });
        }
        m.bars.push(Bar { handle: "B".into(), ni: "1".into(), nf: "2".into(), ..Default::default() });
        let rep = m.mesh_regions(&[region("S", rect(0.0, 0.0, 6.0, 4.0, 3.0), vec![], 0.5)]);
        assert!((rep[0].area - 24.0).abs() < 1e-9);
        // the beam along the edge now goes node to node of the mesh
        assert!(m.bars.len() > 1);
        assert!(m.bars.iter().all(|b| (pos(&m, &b.ni)[2]).abs() < 1e-9 && (pos(&m, &b.nf)[2]).abs() < 1e-9));
        // the column's node is a corner of plates
        assert!(m.plates.iter().filter(|p| p.nodes.contains(&"3".to_string())).count() == 4);
        assert_eq!(hanging_nodes(&m), 0);
    }

    #[test]
    fn inclined_regions_are_reported() {
        let mut m = Model::default();
        let r = region("F", vec![[0.0, 0.0, 0.0], [1.2, 0.0, 0.0], [1.2, 1.5, 2.5], [0.0, 1.5, 2.5]], vec![], 0.5);
        let rep = m.mesh_regions(&[r]);
        assert!(!rep[0].skipped.is_empty() && m.plates.is_empty());
    }
}
