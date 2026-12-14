//! Editing operations on a [`Model`], keeping its references consistent
//! (bar -> node handles, bar -> section index, loads stored in their owner).

use crate::model::*;

/// Data for [`Model::add_slab`].
#[derive(Debug, Clone)]
pub struct SlabSpec {
    /// Corners in perimeter order.
    pub corners: [[f64; 3]; 4],
    /// Target grid spacing (the grid is regular, at most this spacing).
    pub spacing: f64,
    /// Thickness.
    pub thickness: f64,
    pub material: String,
    /// `alivianado`: 1 = solid, 0.5 = 50 % lighter...
    pub lightening: f64,
    /// Additional dead load per unit area (`g`) and its load state.
    pub g: f64,
    pub g_state: i32,
    /// Live load per unit area (`p`) and its load state.
    pub p: f64,
    pub p_state: i32,
}

/// Result of [`Model::add_slab`].
#[derive(Debug, Clone, Default)]
pub struct SlabAdded {
    pub handle: String,
    pub nodes: usize,
    pub bars: usize,
    /// Existing bars that could not be split along the edges.
    pub not_split: Vec<String>,
}
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    NodeNotFound(String),
    SameNode(String),
    HandleInUse(String),
    EmptyHandle,
    /// A plate needs 3 or 4 different nodes.
    PlateNodes,
    ThicknessNotPositive,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::NodeNotFound(h) => write!(f, "node '{h}' does not exist"),
            EditError::SameNode(h) => write!(f, "a bar cannot start and end at node '{h}'"),
            EditError::HandleInUse(h) => write!(f, "handle '{h}' is already used"),
            EditError::EmptyHandle => write!(f, "empty handle"),
            EditError::PlateNodes => write!(f, "a plate needs 3 or 4 different nodes"),
            EditError::ThicknessNotPositive => write!(f, "the thickness must be positive"),
        }
    }
}

impl std::error::Error for EditError {}

impl Model {
    fn used_handles(&self) -> HashSet<&str> {
        let mut s: HashSet<&str> = HashSet::new();
        s.extend(self.nodes.iter().map(|n| n.handle.as_str()));
        s.extend(self.bars.iter().map(|b| b.handle.as_str()));
        s.extend(self.plates.iter().map(|x| x.handle.as_str()));
        s.extend(self.slabs.iter().map(|x| x.handle.as_str()));
        s.extend(self.walls.iter().map(|x| x.handle.as_str()));
        s.extend(self.beams.iter().map(|x| x.handle.as_str()));
        s.extend(self.columns.iter().map(|x| x.handle.as_str()));
        s
    }

    /// `e3d.GetNewHandle`: `Hex(counter)`, unique among every element.
    /// The counter starts after the number of elements, as files loaded from
    /// disk have no stored `LastHandle`.
    pub fn new_handle(&self) -> String {
        let used = self.used_handles();
        let mut n = used.len() as u64;
        loop {
            n += 1;
            let h = format!("{n:X}");
            if !used.contains(h.as_str()) {
                return h;
            }
        }
    }

    /// Node at (x, y, z) within `tol` on every axis (`AddNudo` CheckExisting).
    pub fn find_node_at(&self, x: f64, y: f64, z: f64, tol: f64) -> Option<usize> {
        self.nodes.iter().position(|n| (n.x - x).abs() <= tol && (n.y - y).abs() <= tol && (n.z - z).abs() <= tol)
    }

    /// `e3d.AddNudo`: returns the handle of the new node.
    pub fn add_node(&mut self, x: f64, y: f64, z: f64) -> String {
        let handle = self.new_handle();
        self.nodes.push(Node { handle: handle.clone(), x, y, z, support: None, loads: Vec::new() });
        handle
    }

    /// `e3d.AddBarra`. `section` defaults to the first section.
    pub fn add_bar(&mut self, ni: &str, nf: &str, material: &str, section: Option<usize>) -> Result<String, EditError> {
        for h in [ni, nf] {
            if self.node(h).is_none() {
                return Err(EditError::NodeNotFound(h.to_string()));
            }
        }
        if ni == nf {
            return Err(EditError::SameNode(ni.to_string()));
        }
        let handle = self.new_handle();
        let section = section.or(if self.sections.is_empty() { None } else { Some(0) });
        self.bars.push(Bar {
            handle: handle.clone(),
            ni: ni.to_string(),
            nf: nf.to_string(),
            material: material.to_string(),
            section,
            group: "0".into(),
            ..Default::default()
        });
        Ok(handle)
    }

    /// Removes a node and every bar that uses it. Returns the removed bars.
    pub fn remove_node(&mut self, index: usize) -> Vec<String> {
        let h = self.nodes.remove(index).handle;
        let removed: Vec<String> = self.bars.iter().filter(|b| b.ni == h || b.nf == h).map(|b| b.handle.clone()).collect();
        self.bars.retain(|b| b.ni != h && b.nf != h);
        // a plate cannot lose a corner: it goes too
        self.plates.retain(|p| !p.nodes.contains(&h));
        removed
    }

    pub fn remove_bar(&mut self, index: usize) {
        self.bars.remove(index);
    }

    /// `e3d.PurgarNudos`: removes nodes no bar uses. Returns how many.
    pub fn purge_loose_nodes(&mut self) -> usize {
        let mut used: HashSet<String> = self.bars.iter().flat_map(|b| [b.ni.clone(), b.nf.clone()]).collect();
        used.extend(self.plates.iter().flat_map(|p| p.nodes.iter().cloned()));
        let before = self.nodes.len();
        self.nodes.retain(|n| used.contains(&n.handle));
        before - self.nodes.len()
    }

    /// Renames a node and updates the bars that use it.
    pub fn rename_node(&mut self, index: usize, new: &str) -> Result<(), EditError> {
        let new = new.trim();
        if new.is_empty() {
            return Err(EditError::EmptyHandle);
        }
        let old = self.nodes[index].handle.clone();
        if old == new {
            return Ok(());
        }
        if self.used_handles().contains(new) {
            return Err(EditError::HandleInUse(new.to_string()));
        }
        self.nodes[index].handle = new.to_string();
        for b in &mut self.bars {
            if b.ni == old {
                b.ni = new.to_string();
            }
            if b.nf == old {
                b.nf = new.to_string();
            }
        }
        for p in &mut self.plates {
            for n in p.nodes.iter_mut().filter(|n| **n == old) {
                *n = new.to_string();
            }
        }
        Ok(())
    }

    /// Adds a plate (shell element) on 3 or 4 existing nodes in perimeter order; with 3 the last one
    /// repeats (a triangle). Returns its handle.
    pub fn add_plate(&mut self, nodes: &[&str], thickness: f64, material: &str) -> Result<String, EditError> {
        if !(3..=4).contains(&nodes.len()) {
            return Err(EditError::PlateNodes);
        }
        for h in nodes {
            if self.node(h).is_none() {
                return Err(EditError::NodeNotFound(h.to_string()));
            }
        }
        let distinct: HashSet<&&str> = nodes.iter().collect();
        if distinct.len() != nodes.len() {
            return Err(EditError::PlateNodes);
        }
        if thickness.is_nan() || thickness <= 0.0 {
            return Err(EditError::ThicknessNotPositive);
        }
        let handle = self.new_handle();
        let last = nodes[nodes.len() - 1];
        let n = |i: usize| nodes.get(i).copied().unwrap_or(last).to_string();
        self.plates.push(Plate { handle: handle.clone(), nodes: [n(0), n(1), n(2), n(3)], thickness, material: material.to_string(), slab: String::new(), loads: Vec::new() });
        Ok(handle)
    }

    pub fn remove_plate(&mut self, index: usize) {
        self.plates.remove(index);
    }

    /// Adds a section, returns its index.
    pub fn add_section(&mut self, mut s: Section) -> usize {
        s.handle = self.sections.len().to_string();
        self.sections.push(s);
        self.sections.len() - 1
    }

    /// Removes a section; bars, beams and columns that used it fall back to
    /// the first section (as Gambas does for an unknown section).
    pub fn remove_section(&mut self, index: usize) {
        self.sections.remove(index);
        let fix = |s: &mut Option<usize>| {
            *s = match *s {
                Some(i) if i == index => Some(0),
                Some(i) if i > index => Some(i - 1),
                other => other,
            };
        };
        let empty = self.sections.is_empty();
        for b in &mut self.bars {
            fix(&mut b.section);
            if empty {
                b.section = None;
            }
        }
        for v in &mut self.beams {
            fix(&mut v.section);
        }
        for c in &mut self.columns {
            fix(&mut c.section);
        }
    }

    /// `e3d.GetSeccion`: rectangular section `a` (width, local z) x `b`
    /// (depth, local y), reused if one with the same dimensions exists.
    pub fn rect_section(&mut self, a: f64, b: f64) -> usize {
        if let Some(i) = self.sections.iter().position(|s| s.kind == "G-Rectangular" && (s.a - a).abs() < 1e-9 && (s.b - b).abs() < 1e-9) {
            return i;
        }
        self.add_section(Section {
            name: format!("R{a:.2}x{b:.2}"),
            kind: "G-Rectangular".into(),
            a,
            b,
            area: a * b,
            iz: a * b * b * b / 12.0,
            iy: a * a * a * b / 12.0,
            ip: a * a * a * b / 12.0 + a * b * b * b / 12.0,
            wy: a * a * b / 8.0,
            wz: a * b * b / 8.0,
            ..Default::default()
        })
    }

    /// Splits bar `index` at the given nodes (interior points of the bar, any
    /// order). The pieces keep the bar's data; hinges stay at the outer ends.
    /// Loads: uniform and temperature loads are copied to every piece, point
    /// and partial loads go to the piece(s) they fall on with their
    /// positions shifted; triangular loads cannot be split (returns false and
    /// leaves the bar unchanged). Returns false if nothing was split.
    pub fn split_bar(&mut self, index: usize, nodes: &[String]) -> bool {
        let b = self.bars[index].clone();
        let (Some(na), Some(nb)) = (self.node(&b.ni), self.node(&b.nf)) else { return false };
        let (pa, pb) = ([na.x, na.y, na.z], [nb.x, nb.y, nb.z]);
        let l = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2) + (pb[2] - pa[2]).powi(2)).sqrt();
        if l == 0.0 || b.loads.iter().any(|c| matches!(c.kind % 20, 5 | 6)) {
            return false;
        }
        // positions along the bar
        let mut cuts: Vec<(f64, String)> = nodes
            .iter()
            .filter_map(|h| {
                let n = self.node(h)?;
                let t = ((n.x - pa[0]) * (pb[0] - pa[0]) + (n.y - pa[1]) * (pb[1] - pa[1]) + (n.z - pa[2]) * (pb[2] - pa[2])) / l;
                (t > 1e-9 * l && t < l * (1.0 - 1e-9)).then(|| (t, h.clone()))
            })
            .collect();
        if cuts.is_empty() {
            return false;
        }
        cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
        cuts.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-9 * l);
        let mut stations = vec![(0.0, b.ni.clone())];
        stations.extend(cuts);
        stations.push((l, b.nf.clone()));
        let mut pieces = Vec::new();
        for k in 0..stations.len() - 1 {
            let (x0, x1) = (stations[k].0, stations[k + 1].0);
            let mut piece = Bar { ni: stations[k].1.clone(), nf: stations[k + 1].1.clone(), loads: Vec::new(), ..b.clone() };
            piece.handle = if k == 0 { b.handle.clone() } else { String::new() };
            // hinges only at the original ends
            let start_hinge = k == 0 && matches!(b.releases, 1 | 3);
            let end_hinge = k + 2 == stations.len() && matches!(b.releases, 2 | 3);
            piece.releases = match (start_hinge, end_hinge) {
                _ if !matches!(b.releases, 0..=3) => b.releases,
                (true, true) => 3,
                (true, false) => 1,
                (false, true) => 2,
                _ => 0,
            };
            for c in &b.loads {
                match c.kind % 20 {
                    1 => {
                        let last = k + 2 == stations.len();
                        if c.a >= x0 && (c.a < x1 || (last && c.a <= x1)) {
                            piece.loads.push(BarLoad { a: c.a - x0, ..*c });
                        }
                    }
                    3 => {
                        let (s, e) = (c.a.max(x0), (c.a + c.b).min(x1));
                        if e > s {
                            piece.loads.push(BarLoad { a: s - x0, b: e - s, ..*c });
                        }
                    }
                    _ => piece.loads.push(*c),
                }
            }
            pieces.push(piece);
        }
        self.bars.remove(index);
        for (k, mut piece) in pieces.into_iter().enumerate() {
            if piece.handle.is_empty() {
                piece.handle = self.new_handle();
            }
            self.bars.insert(index + k, piece);
        }
        true
    }

    /// Splits every bar (except slab and wall grid bars) that has some of
    /// `nodes` inside it, within `tol`. Returns the bars that could not be
    /// split (triangular loads).
    pub fn split_bars_at(&mut self, nodes: &[String], tol: f64) -> Vec<String> {
        let mut skipped = Vec::new();
        let mut i = 0;
        while i < self.bars.len() {
            let b = &self.bars[i];
            // slab bars too: a neighbour slab on another grid must connect
            if b.kind == 4 {
                i += 1;
                continue;
            }
            let (Some(na), Some(nb)) = (self.node(&b.ni), self.node(&b.nf)) else {
                i += 1;
                continue;
            };
            let (pa, pb) = ([na.x, na.y, na.z], [nb.x, nb.y, nb.z]);
            let d = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let inside: Vec<String> = nodes
                .iter()
                .filter(|h| **h != b.ni && **h != b.nf)
                .filter(|h| {
                    let Some(n) = self.node(h) else { return false };
                    let v = [n.x - pa[0], n.y - pa[1], n.z - pa[2]];
                    let t = (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / l2;
                    if t <= 0.0 || t >= 1.0 {
                        return false;
                    }
                    let off = [v[0] - t * d[0], v[1] - t * d[1], v[2] - t * d[2]];
                    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() <= tol
                })
                .cloned()
                .collect();
            if !inside.is_empty() {
                let handle = b.handle.clone();
                let n_inside = inside.len();
                if self.split_bar(i, &inside) {
                    i += n_inside; // skip the new pieces
                } else {
                    skipped.push(handle);
                }
            }
            i += 1;
        }
        skipped
    }

    /// Recounts the informational totals written to the file header.
    pub fn refresh_totals(&mut self) {
        self.total_node_loads = self.count_node_loads() as i32;
        self.total_bar_loads = self.bars.iter().map(|b| b.loads.iter().filter(|c| c.state <= 10).count()).sum::<usize>() as i32;
    }
}

impl Model {
    /// A slab as a grillage of bars, as Gambas `formGenerarPlantaTipo`
    /// builds it: a regular grid over the 4 corners, every grid bar of type
    /// 3 (`tipo_losa`) belonging to the slab (`grupo` = slab handle) with a
    /// rectangular section (half the perpendicular spacing) x thickness.
    /// Existing nodes within 0.5 mm are reused and existing bars along the
    /// edges are split at the new nodes, so the slab is connected to its
    /// beams. Surface loads g and p become uniform loads (global, type 22) on
    /// the grid bars with their tributary width, so that the totals are
    /// exactly g x area and p x area.
    pub fn add_slab(&mut self, spec: &SlabSpec) -> SlabAdded {
        let [c1, c2, c4, c3] = spec.corners; // c1-c2: "x" side, c1-c3: "z" side
        let len = |a: [f64; 3], b: [f64; 3]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        let lx = len(c1, c2).max(len(c3, c4));
        let lz = len(c1, c3).max(len(c2, c4));
        let s = if spec.spacing > 0.0 { spec.spacing } else { 1.0 };
        let nx = ((lx / s).ceil() as usize).max(1);
        let nz = ((lz / s).ceil() as usize).max(1);
        let lerp = |a: [f64; 3], b: [f64; 3], t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
        let before_nodes = self.nodes.len();
        // grid nodes, reusing existing ones
        let mut grid = vec![vec![String::new(); nx + 1]; nz + 1];
        for (j, row) in grid.iter_mut().enumerate() {
            let (ci, cf) = (lerp(c1, c3, j as f64 / nz as f64), lerp(c2, c4, j as f64 / nz as f64));
            for (i, h) in row.iter_mut().enumerate() {
                let p = lerp(ci, cf, i as f64 / nx as f64);
                *h = match self.find_node_at(p[0], p[1], p[2], 0.0005) {
                    Some(k) => self.nodes[k].handle.clone(),
                    None => self.add_node(p[0], p[1], p[2]),
                };
            }
        }
        let handle = self.new_handle();
        let new_nodes: Vec<String> = grid.iter().flatten().cloned().collect();
        let not_split = self.split_bars_at(&new_nodes, 0.0005);

        let (dx, dz) = (lx / nx as f64, lz / nz as f64);
        let sec_x = self.rect_section(dz / 2.0, spec.thickness); // bars along x
        let sec_z = self.rect_section(dx / 2.0, spec.thickness); // bars along z
        let mut bars = 0;
        let mut add_piece = |m: &mut Model, a: &str, b: &str, sec: usize, axis: i16, width: f64, i: usize, j: usize| {
            // an edge shared with a beam or another slab: no second bar,
            // the existing one takes the load of this side
            if let Some(x) = m.bars.iter_mut().find(|x| (x.ni == a && x.nf == b) || (x.ni == b && x.nf == a)) {
                for (q, state) in [(spec.g, spec.g_state), (spec.p, spec.p_state)] {
                    if q != 0.0 {
                        x.loads.push(BarLoad { kind: 22, py: -q * width, state, ..Default::default() });
                    }
                }
                return;
            }
            if m.add_bar(a, b, &spec.material, Some(sec)).is_ok() {
                let bar = m.bars.last_mut().unwrap();
                bar.kind = 3;
                bar.group = handle.clone();
                bar.axis = axis as i32;
                bar.pos_x = i as i32;
                bar.pos_z = j as i32;
                for (q, state) in [(spec.g, spec.g_state), (spec.p, spec.p_state)] {
                    if q != 0.0 {
                        bar.loads.push(BarLoad { kind: 22, py: -q * width, state, ..Default::default() });
                    }
                }
                bars += 1;
            }
        };
        // an edge bar runs through the nodes already on it (a neighbour
        // slab on another grid): one piece between each pair
        let mut add = |m: &mut Model, a: &str, b: &str, sec: usize, axis: i16, width: f64, i: usize, j: usize, edge: bool| {
            let mut chain = vec![(0.0, a.to_string())];
            if edge {
                let (Some(pa), Some(pb)) = (m.node(a), m.node(b)) else { return };
                let (pa, d) = ([pa.x, pa.y, pa.z], [pb.x - pa.x, pb.y - pa.y, pb.z - pa.z]);
                let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                for n in &m.nodes {
                    let v = [n.x - pa[0], n.y - pa[1], n.z - pa[2]];
                    let t = (v[0] * d[0] + v[1] * d[1] + v[2] * d[2]) / l2;
                    if t <= 1e-9 || t >= 1.0 - 1e-9 {
                        continue;
                    }
                    let off = [v[0] - t * d[0], v[1] - t * d[1], v[2] - t * d[2]];
                    if (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() <= 0.0005 {
                        chain.push((t, n.handle.clone()));
                    }
                }
                chain.sort_by(|x, y| x.0.total_cmp(&y.0));
            }
            chain.push((1.0, b.to_string()));
            for w in chain.windows(2) {
                add_piece(m, &w[0].1, &w[1].1, sec, axis, width, i, j);
            }
        };
        // tributary widths: half the spacing (two directions share the
        // load), a quarter on the edge rows/columns
        for j in 0..=nz {
            let w = if j == 0 || j == nz { dz / 4.0 } else { dz / 2.0 };
            for i in 0..nx {
                let (a, b) = (grid[j][i].clone(), grid[j][i + 1].clone());
                add(self, &a, &b, sec_x, 1, w, i, j, j == 0 || j == nz);
            }
        }
        for i in 0..=nx {
            let w = if i == 0 || i == nx { dx / 4.0 } else { dx / 2.0 };
            for j in 0..nz {
                let (a, b) = (grid[j][i].clone(), grid[j + 1][i].clone());
                add(self, &a, &b, sec_z, 2, w, i, j, i == 0 || i == nx);
            }
        }
        let area = {
            // two triangles
            let tri = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
                let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / 2.0
            };
            tri(c1, c2, c4) + tri(c1, c4, c3)
        };
        let _ = area;
        self.slabs.push(Slab {
            name: format!("L{}", self.slabs.len() + 1),
            number: self.slabs.len() as i32 + 1,
            handle: handle.clone(),
            nodes: [grid[0][0].clone(), grid[0][nx].clone(), grid[nz][0].clone(), grid[nz][nx].clone()],
            d: spec.thickness,
            material: spec.material.clone(),
            g: spec.g,
            p: spec.p,
            lightening: spec.lightening,
            dx_grid: dx,
            dz_grid: dz,
            nx_grid: nx as f64,
            nz_grid: nz as f64,
            ..Default::default()
        });
        SlabAdded { handle, nodes: self.nodes.len() - before_nodes, bars, not_split }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Model {
        let mut m = Model::default();
        let a = m.add_node(0.0, 0.0, 0.0);
        let b = m.add_node(0.0, 3.0, 0.0);
        let c = m.add_node(4.0, 3.0, 0.0);
        m.add_bar(&a, &b, "Unitario", None).unwrap();
        m.add_bar(&b, &c, "Unitario", None).unwrap();
        m
    }

    #[test]
    fn handles_are_unique_hex() {
        let mut m = frame();
        let all: HashSet<String> = m.nodes.iter().map(|n| n.handle.clone()).chain(m.bars.iter().map(|b| b.handle.clone())).collect();
        assert_eq!(all.len(), 5);
        let h = m.add_node(9.0, 9.0, 9.0);
        assert!(!all.contains(&h));
        assert!(u64::from_str_radix(&h, 16).is_ok());
    }

    #[test]
    fn add_bar_checks_nodes() {
        let mut m = frame();
        assert_eq!(m.add_bar("zz", "1", "Unitario", None), Err(EditError::NodeNotFound("zz".into())));
        let h = m.nodes[0].handle.clone();
        assert_eq!(m.add_bar(&h, &h, "Unitario", None), Err(EditError::SameNode(h)));
        assert_eq!(m.bars[0].section, Some(0)); // "unitaria"
    }

    #[test]
    fn remove_node_removes_its_bars() {
        let mut m = frame();
        let removed = m.remove_node(1); // the corner node
        assert_eq!(removed.len(), 2);
        assert!(m.bars.is_empty());
        assert_eq!(m.purge_loose_nodes(), 2);
    }

    #[test]
    fn rename_updates_bars() {
        let mut m = frame();
        m.rename_node(1, "corner").unwrap();
        assert_eq!(m.bars[0].nf, "corner");
        assert_eq!(m.bars[1].ni, "corner");
        let other = m.nodes[0].handle.clone();
        assert_eq!(m.rename_node(1, &other), Err(EditError::HandleInUse(other)));
    }

    #[test]
    fn plates_follow_their_nodes() {
        let mut m = Model::default();
        let hs: Vec<String> = (0..5).map(|i| m.add_node(i as f64, 0.0, (i % 2) as f64)).collect();
        let p = m.add_plate(&[&hs[0], &hs[1], &hs[2], &hs[3]], 0.1, "H").unwrap();
        let t = m.add_plate(&[&hs[0], &hs[1], &hs[4]], 0.2, "H").unwrap();
        assert_eq!(m.plates[1].nodes[3], m.plates[1].nodes[2], "a triangle repeats its last node");
        assert!(m.used_handles().contains(p.as_str()) && m.used_handles().contains(t.as_str()));
        assert_eq!(m.add_plate(&[&hs[0], &hs[0], &hs[1]], 0.1, "H"), Err(EditError::PlateNodes));
        assert_eq!(m.add_plate(&[&hs[0], &hs[1]], 0.1, "H"), Err(EditError::PlateNodes));
        assert_eq!(m.add_plate(&[&hs[0], &hs[1], "nope"], 0.1, "H"), Err(EditError::NodeNotFound("nope".into())));
        assert_eq!(m.add_plate(&[&hs[0], &hs[1], &hs[2]], 0.0, "H"), Err(EditError::ThicknessNotPositive));
        // loose nodes: those of plates are not loose
        assert_eq!(m.purge_loose_nodes(), 0);
        // renaming a node renames it in the plates
        m.rename_node(1, "NEW").unwrap();
        assert!(m.plates.iter().all(|q| q.nodes.contains(&"NEW".to_string())));
        // removing a corner removes the plates that use it
        let i = m.node_index(&hs[3]).unwrap();
        m.remove_node(i);
        assert_eq!(m.plates.len(), 1);
        assert_eq!(m.plates[0].handle, t);
        m.remove_plate(0);
        assert!(m.plates.is_empty());
    }

    #[test]
    fn remove_section_reindexes() {
        let mut m = frame();
        let s1 = m.add_section(Section { name: "A".into(), area: 2.0, ..Default::default() });
        let s2 = m.add_section(Section { name: "B".into(), area: 3.0, ..Default::default() });
        m.bars[0].section = Some(s1);
        m.bars[1].section = Some(s2);
        m.remove_section(s1);
        assert_eq!(m.bars[0].section, Some(0));
        assert_eq!(m.section(m.bars[1].section).unwrap().name, "B");
    }
}

#[cfg(test)]
mod slab_tests {
    use super::*;

    fn total_py(m: &Model, state: i32) -> f64 {
        m.bars
            .iter()
            .map(|b| {
                let l = m.bar_length(b).unwrap();
                b.loads.iter().filter(|c| c.state == state).map(|c| c.py * l).sum::<f64>()
            })
            .sum()
    }

    #[test]
    fn split_keeps_loads_and_hinges() {
        let mut m = Model::default();
        let a = m.add_node(0.0, 0.0, 0.0);
        let b = m.add_node(4.0, 0.0, 0.0);
        let c = m.add_node(1.0, 0.0, 0.0);
        m.add_bar(&a, &b, "Unitario", None).unwrap();
        m.bars[0].releases = 3;
        m.bars[0].loads.push(BarLoad { kind: 2, py: -1.0, state: 1, ..Default::default() });
        m.bars[0].loads.push(BarLoad { kind: 1, py: -5.0, a: 3.0, state: 1, ..Default::default() });
        m.bars[0].loads.push(BarLoad { kind: 3, py: -2.0, a: 0.5, b: 1.0, state: 1, ..Default::default() });
        assert!(m.split_bar(0, &[c.clone()]));
        assert_eq!(m.bars.len(), 2);
        assert_eq!((m.bars[0].ni.as_str(), m.bars[0].nf.as_str()), (a.as_str(), c.as_str()));
        assert_eq!((m.bars[0].releases, m.bars[1].releases), (1, 2));
        // uniform on both, point load on the second at 2.0, partial split 0.5+0.5
        assert_eq!(m.bars[1].loads.iter().find(|l| l.kind == 1).unwrap().a, 2.0);
        let parts: Vec<(f64, f64)> = m.bars.iter().flat_map(|b| b.loads.iter().filter(|l| l.kind == 3).map(|l| (l.a, l.b))).collect();
        assert_eq!(parts, vec![(0.5, 0.5), (0.0, 0.5)]);
    }

    #[test]
    fn slab_grillage_connects_edges_and_loads_exactly() {
        let mut m = Model::default();
        // 4 x 3 bay with edge beams
        let p = [[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 3.0], [0.0, 3.0, 3.0]];
        let h: Vec<String> = p.iter().map(|q| m.add_node(q[0], q[1], q[2])).collect();
        for k in 0..4 {
            m.add_bar(&h[k], &h[(k + 1) % 4], "Hormigon_H21", None).unwrap();
            m.bars[k].kind = 2;
        }
        let r = m.add_slab(&SlabSpec { corners: p, spacing: 1.0, thickness: 0.12, material: "Hormigon_H21".into(), lightening: 1.0, g: 0.2, g_state: 2, p: 0.3, p_state: 3 });
        assert!(r.not_split.is_empty());
        // 4 x 3 cells: (5 x 4) nodes, 16 already existed? no: 4 corners existed
        assert_eq!(r.nodes, 20 - 4);
        // the 14 edge pieces are the beams
        assert_eq!(r.bars, 4 * 4 + 5 * 3 - 14);
        // edge beams split at the grid nodes: 4 + 3 + 4 + 3 pieces
        assert_eq!(m.bars.iter().filter(|b| b.kind == 2).count(), 14);
        // totals: g x area and p x area
        assert!((total_py(&m, 2) + 0.2 * 12.0).abs() < 1e-9, "{}", total_py(&m, 2));
        assert!((total_py(&m, 3) + 0.3 * 12.0).abs() < 1e-9);
        assert_eq!(m.slabs.len(), 1);
    }
}
