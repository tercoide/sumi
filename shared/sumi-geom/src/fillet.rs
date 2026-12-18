//! Redondear una arista de una MESH (`MeshFillet`, Cmd FILLET y CHAMFER): la arista donde se encuentran dos caras planas
//! pasa a ser una tira de caras a lo largo de un arco de radio r tangente a ambas. Las dos caras se recortan a las rectas
//! tangentes, y en cada extremo de la arista la cara del extremo (en la esquina de tres caras de una caja) toma el arco
//! en lugar del vértice, así el cuerpo sigue cerrado. Una arista convexa se redondea (se quita material), una cóncava se
//! rellena. Una esquina (un vértice de tres caras) se redondea igual: sus tres aristas enteras con el mismo radio, unidas
//! por un triángulo de esfera centrada a r de las tres caras. Un chaflán es lo mismo con una cara plana en lugar del arco.

use glam::DVec3;
use std::collections::HashMap;

const MIN_ANGLE: f64 = 1.0;
const MAX_ANGLE: f64 = 179.0;
/// Qué tan cerca debe estar un punto dado de un vértice (`Config.NodeTolerance`)
const NODE_TOLERANCE: f64 = 0.001;

pub struct Fillet {
    pub pos: Vec<DVec3>,
    pub idx: Vec<Vec<usize>>,
    keys: HashMap<(i64, i64, i64), usize>,
    /// "a,b" (a < b) -> sus caras, en el orden en que se encuentran
    edges: Vec<((usize, usize), Vec<usize>)>,
    size: &'static str,
}

fn key(p: DVec3) -> (i64, i64, i64) {
    ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64)
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

impl Fillet {
    /// Lee las caras de una malla (posiciones a menos de 0,01 mm son una)
    pub fn new(faces: &[Vec<DVec3>], chamfer: bool) -> Fillet {
        let mut m = Fillet { pos: Vec::new(), idx: Vec::new(), keys: HashMap::new(), edges: Vec::new(), size: if chamfer { "distance" } else { "radius" } };
        for f in faces {
            let mut ix: Vec<usize> = Vec::new();
            for p in f {
                let k = m.add_pos(*p);
                if ix.last() != Some(&k) {
                    ix.push(k);
                }
            }
            while ix.len() > 1 && ix.last() == ix.first() {
                ix.pop();
            }
            if ix.len() >= 3 {
                m.idx.push(ix);
            }
        }
        m.make_edges();
        m
    }

    fn add_pos(&mut self, p: DVec3) -> usize {
        if let Some(&i) = self.keys.get(&key(p)) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(key(p), self.pos.len() - 1);
        self.pos.len() - 1
    }

    fn make_edges(&mut self) {
        self.edges.clear();
        for (i, ix) in self.idx.iter().enumerate() {
            for j in 0..ix.len() {
                let k = pair(ix[j], ix[(j + 1) % ix.len()]);
                match self.edges.iter_mut().find(|e| e.0 == k) {
                    Some(e) => e.1.push(i),
                    None => self.edges.push((k, vec![i])),
                }
            }
        }
    }

    fn edge(&self, a: usize, b: usize) -> Option<&Vec<usize>> {
        let k = pair(a, b);
        self.edges.iter().find(|e| e.0 == k).map(|e| &e.1)
    }

    fn find_pos(&self, p: DVec3) -> Option<usize> {
        let mut best = NODE_TOLERANCE.max(1e-6);
        let mut out = None;
        for (i, q) in self.pos.iter().enumerate() {
            let d = p.distance(*q);
            if d <= best {
                best = d;
                out = Some(i);
            }
        }
        out
    }

    fn normal(&self, f: usize) -> Option<DVec3> {
        let ix = &self.idx[f];
        let mut n = DVec3::ZERO;
        for j in 0..ix.len() {
            let (p, q) = (self.pos[ix[j]], self.pos[ix[(j + 1) % ix.len()]]);
            n += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
        }
        n.try_normalize()
    }

    fn follows(ix: &[usize], a: usize, b: usize) -> bool {
        ix.iter().position(|&k| k == a).is_some_and(|j| ix[(j + 1) % ix.len()] == b)
    }

    fn prev_of(ix: &[usize], a: usize) -> usize {
        let j = ix.iter().position(|&k| k == a).unwrap_or(0);
        ix[(j + ix.len() - 1) % ix.len()]
    }

    fn next_of(ix: &[usize], a: usize) -> usize {
        let j = ix.iter().position(|&k| k == a).unwrap_or(0);
        ix[(j + 1) % ix.len()]
    }

    /// Orienta la pieza de la cara f0: cada tramo de aristas opuesto por sus dos caras; hacia afuera cuando es cerrada
    fn orient(&mut self, f0: usize) -> Result<(), String> {
        let mut done = vec![false; self.idx.len()];
        let mut queue = std::collections::VecDeque::from([f0]);
        let mut piece = Vec::new();
        done[f0] = true;
        let mut closed = true;
        while let Some(f) = queue.pop_front() {
            piece.push(f);
            let ix = self.idx[f].clone();
            for j in 0..ix.len() {
                let (a, b) = (ix[j], ix[(j + 1) % ix.len()]);
                let fs = self.edge(a, b).cloned().unwrap_or_default();
                if fs.len() != 2 {
                    closed = false;
                    continue;
                }
                let g = if fs[0] == f { fs[1] } else { fs[0] };
                if g == f {
                    continue;
                }
                if Self::follows(&self.idx[g], a, b) {
                    if done[g] {
                        return Err("The faces of the mesh can't be oriented consistently".into());
                    }
                    self.idx[g].reverse();
                }
                if !done[g] {
                    done[g] = true;
                    queue.push_back(g);
                }
            }
        }
        if !closed {
            return Ok(());
        }
        let vol: f64 = piece.iter().map(|&f| {
            let ix = &self.idx[f];
            (1..ix.len() - 1).map(|j| self.pos[ix[0]].dot(self.pos[ix[j]].cross(self.pos[ix[j + 1]]))).sum::<f64>()
        }).sum();
        if vol < 0.0 {
            for &f in &piece {
                self.idx[f].reverse();
            }
        }
        Ok(())
    }

    /// La cara en el extremo i además de f1 y f2 (None: abierto allí); más de una es un error
    fn end_face(&self, i: usize, f1: usize, f2: usize) -> Result<Option<usize>, String> {
        let mut found = None;
        for f in 0..self.idx.len() {
            if f == f1 || f == f2 || !self.idx[f].contains(&i) {
                continue;
            }
            if found.is_some() {
                return Err("More than three faces meet at an end of that edge".into());
            }
            found = Some(f);
        }
        Ok(found)
    }

    #[allow(clippy::too_many_arguments)]
    fn section_arc(p0: DVec3, n1: DVec3, u1: DVec3, u2: DVec3, t: f64, r: f64, convex: bool, seg: usize) -> Vec<DVec3> {
        let c = p0 + u1 * t + n1 * if convex { -r } else { r };
        let (a, b) = (p0 + u1 * t - c, p0 + u2 * t - c);
        let phi = (a.dot(b) / (r * r)).clamp(-1.0, 1.0).acos();
        (0..=seg).map(|k| {
            let s = k as f64 / seg as f64;
            c + (a * ((1.0 - s) * phi).sin() + b * (s * phi).sin()) / phi.sin()
        }).collect()
    }

    fn on_side(q: DVec3, p0: DVec3, p1: DVec3) -> bool {
        let v = p1 - p0;
        let l2 = v.dot(v);
        if l2 == 0.0 {
            return false;
        }
        let s = (q - p0).dot(v) / l2;
        s > 0.0 && s < 1.0 - 1e-9
    }

    #[allow(clippy::too_many_arguments)]
    fn end_arc(&self, i: usize, n1i: usize, n2i: usize, d: DVec3, n1: DVec3, u1: DVec3, u2: DVec3, t: f64, r: f64, convex: bool, seg: usize) -> Result<Vec<DVec3>, String> {
        let p0 = self.pos[i];
        let nend = (self.pos[n1i] - p0).cross(self.pos[n2i] - p0).try_normalize().unwrap_or(d);
        let den = d.dot(nend);
        if den.abs() < 0.05 {
            return Err("The face at an end of the edge is almost parallel to it".into());
        }
        let arc: Vec<DVec3> = Self::section_arc(p0, n1, u1, u2, t, r, convex, seg).into_iter().map(|q| q + d * ((p0 - q).dot(nend) / den)).collect();
        if !Self::on_side(arc[0], p0, self.pos[n1i]) || !Self::on_side(arc[arc.len() - 1], p0, self.pos[n2i]) {
            return Err(format!("The {} is too large for the faces of that edge", self.size));
        }
        Ok(arc)
    }

    fn replace_vertex(&mut self, f: usize, i: usize, new: &[usize]) {
        let Some(j) = self.idx[f].iter().position(|&k| k == i) else { return };
        self.idx[f].splice(j..=j, new.iter().copied());
    }

    /// Redondea (o achaflana: `size` es entonces la distancia) la arista de a a b
    pub fn edge_fillet(&mut self, a: DVec3, b: DVec3, size: f64, chamfer: bool) -> Result<(), String> {
        if size <= 0.0 {
            return Err(format!("The {} must be more than 0", self.size));
        }
        let not_edge = "That is not an edge of the mesh";
        let (ia, ib) = (self.find_pos(a).ok_or(not_edge)?, self.find_pos(b).ok_or(not_edge)?);
        if ia == ib {
            return Err(not_edge.into());
        }
        let fs = self.edge(ia, ib).cloned().ok_or(not_edge)?;
        if fs.len() != 2 {
            return Err("The edge must be between two faces".into());
        }
        self.orient(fs[0])?;
        let (f1, f2) = if Self::follows(&self.idx[fs[0]], ia, ib) { (fs[0], fs[1]) } else { (fs[1], fs[0]) };
        let (pa, pb) = (self.pos[ia], self.pos[ib]);
        let d = (pb - pa).normalize();
        let (Some(n1), Some(n2)) = (self.normal(f1), self.normal(f2)) else { return Err("A face of the edge has no area".into()) };
        let theta = n1.dot(n2).clamp(-1.0, 1.0).acos().to_degrees();
        if theta < MIN_ANGLE {
            return Err("The faces of that edge are almost flat".into());
        }
        if theta > MAX_ANGLE {
            return Err("The faces of that edge are almost folded onto each other".into());
        }
        let convex = n1.cross(n2).dot(d) > 0.0;
        let (t, r, seg) = if chamfer {
            (size, size / (theta.to_radians() / 2.0).tan(), 1)
        } else {
            (size * (theta.to_radians() / 2.0).tan(), size, ((crate::sweep::segments(size) as f64 * theta / 360.0).ceil() as usize).max(1))
        };
        let (Some(u1), Some(u2)) = (n1.cross(d).try_normalize(), n2.cross(-d).try_normalize()) else { return Err("A face of the edge has no area".into()) };
        let end_a = self.end_face(ia, f1, f2)?;
        let end_b = self.end_face(ib, f1, f2)?;
        let arc_a = self.end_arc(ia, Self::prev_of(&self.idx[f1], ia), Self::next_of(&self.idx[f2], ia), d, n1, u1, u2, t, r, convex, seg)?;
        let arc_b = self.end_arc(ib, Self::next_of(&self.idx[f1], ib), Self::prev_of(&self.idx[f2], ib), d, n1, u1, u2, t, r, convex, seg)?;
        // los puntos nuevos son nuevos aun donde se encuentran con otros
        let aa: Vec<usize> = arc_a.into_iter().map(|p| { self.pos.push(p); self.pos.len() - 1 }).collect();
        let bb: Vec<usize> = arc_b.into_iter().map(|p| { self.pos.push(p); self.pos.len() - 1 }).collect();
        let n = aa.len() - 1;
        self.replace_vertex(f1, ia, &[aa[0]]);
        self.replace_vertex(f1, ib, &[bb[0]]);
        self.replace_vertex(f2, ia, &[aa[n]]);
        self.replace_vertex(f2, ib, &[bb[n]]);
        if let Some(e) = end_a {
            let rev: Vec<usize> = aa.iter().rev().copied().collect();
            self.replace_vertex(e, ia, &rev);
        }
        if let Some(e) = end_b {
            self.replace_vertex(e, ib, &bb);
        }
        for k in 0..n {
            self.idx.push(vec![bb[k], aa[k], aa[k + 1], bb[k + 1]]);
        }
        Ok(())
    }

    /// Redondea (o achaflana) la esquina en v: sus tres aristas y un triángulo de esfera (o plano)
    pub fn corner_fillet(&mut self, v: DVec3, size: f64, chamfer: bool) -> Result<(), String> {
        if size <= 0.0 {
            return Err(format!("The {} must be more than 0", self.size));
        }
        let iv = self.find_pos(v).ok_or("That is not a corner of the mesh")?;
        let corner: Vec<usize> = (0..self.idx.len()).filter(|&f| self.idx[f].contains(&iv)).collect();
        if corner.len() != 3 {
            return Err("Three faces must meet at the corner".into());
        }
        self.orient(corner[0])?;
        let p0 = self.pos[iv];
        let (mut f2s, mut ws, mut ns) = (Vec::new(), Vec::new(), Vec::new());
        for &f in &corner {
            let w = Self::next_of(&self.idx[f], iv);
            ws.push(w);
            let fs = self.edge(iv, w).cloned().unwrap_or_default();
            if fs.len() != 2 {
                return Err("The faces must close around the corner".into());
            }
            let g = if fs[0] == f { fs[1] } else { fs[0] };
            if !corner.contains(&g) {
                return Err("The faces must close around the corner".into());
            }
            f2s.push(g);
            ns.push(self.normal(f).ok_or("A face of the corner has no area")?);
        }
        let pos_in = |f: usize| corner.iter().position(|&c| c == f).unwrap();
        let (mut ds, mut n1s, mut u1s, mut u2s, mut ts, mut rs, mut convexes, mut ends) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        let mut seg = 0usize;
        for k in 0..3 {
            let d = (self.pos[ws[k]] - p0).normalize();
            let (n1, n2) = (ns[k], ns[pos_in(f2s[k])]);
            let theta = n1.dot(n2).clamp(-1.0, 1.0).acos().to_degrees();
            if theta < MIN_ANGLE {
                return Err("The faces of an edge of that corner are almost flat".into());
            }
            if theta > MAX_ANGLE {
                return Err("The faces of an edge of that corner are almost folded onto each other".into());
            }
            let cv = n1.cross(n2).dot(d) > 0.0;
            if k > 0 && cv != convexes[0] {
                return Err("The edges of the corner must be all convex or all concave".into());
            }
            convexes.push(cv);
            let (Some(u1), Some(u2)) = (n1.cross(d).try_normalize(), n2.cross(-d).try_normalize()) else { return Err("A face of the corner has no area".into()) };
            ds.push(d);
            n1s.push(n1);
            u1s.push(u1);
            u2s.push(u2);
            if chamfer {
                ts.push(size);
                rs.push(size / (theta.to_radians() / 2.0).tan());
                seg = 1;
            } else {
                ts.push(size * (theta.to_radians() / 2.0).tan());
                rs.push(size);
                seg = seg.max(((crate::sweep::segments(size) as f64 * theta / 360.0).ceil() as usize).max(1));
            }
            ends.push(self.end_face(ws[k], corner[k], f2s[k])?);
        }
        let mut tans = Vec::new();
        let mut centre = None;
        if chamfer {
            for &f in &corner {
                let e1 = (self.pos[Self::next_of(&self.idx[f], iv)] - p0).try_normalize().ok_or("A face of the corner has no area")?;
                let e2 = (self.pos[Self::prev_of(&self.idx[f], iv)] - p0).try_normalize().ok_or("A face of the corner has no area")?;
                let sn = e1.cross(e2).length();
                if sn < 0.01 {
                    return Err("A face of the corner is too sharp at it".into());
                }
                tans.push(p0 + (e1 + e2) * (size / sn));
            }
        } else {
            let s = if convexes[0] { -size } else { size };
            let den = ns[0].dot(ns[1].cross(ns[2]));
            if den.abs() < 1e-6 {
                return Err("The faces of that corner don't meet at a point".into());
            }
            let c = (ns[1].cross(ns[2]) * (ns[0].dot(p0) + s) + ns[2].cross(ns[0]) * (ns[1].dot(p0) + s) + ns[0].cross(ns[1]) * (ns[2].dot(p0) + s)) / den;
            for k in 0..3 {
                tans.push(c - ns[k] * s);
            }
            centre = Some(c);
        }
        let mut arcs = Vec::new();
        for k in 0..3 {
            let f = corner[k];
            let arc = self.end_arc(ws[k], Self::next_of(&self.idx[f], ws[k]), Self::prev_of(&self.idx[f2s[k]], ws[k]), ds[k], n1s[k], u1s[k], u2s[k], ts[k], rs[k], convexes[k], seg)?;
            for side in [0, seg] {
                let den = (tans[if side == 0 { k } else { pos_in(f2s[k]) }] - p0).dot(ds[k]);
                if den <= 1e-9 || (arc[side] - p0).dot(ds[k]) <= den + 1e-9 {
                    return Err(format!("The {} is too large for the faces of that corner", self.size));
                }
            }
            arcs.push(arc);
        }
        // la malla cambió (`ApplyCorner`)
        let n = seg;
        let tan_i: Vec<usize> = tans.iter().map(|p| { self.pos.push(*p); self.pos.len() - 1 }).collect();
        let mut vrows: Vec<Vec<usize>> = Vec::new();
        for k in 0..3 {
            let mut row = vec![tan_i[k]];
            if n > 1 {
                let arc = Self::section_arc(p0, n1s[k], u1s[k], u2s[k], ts[k], rs[k], convexes[0], n);
                let c = centre.unwrap_or(p0);
                for q in arc.iter().take(n).skip(1) {
                    self.pos.push(*q + ds[k] * (c - *q).dot(ds[k]));
                    row.push(self.pos.len() - 1);
                }
            }
            row.push(tan_i[pos_in(f2s[k])]);
            vrows.push(row);
        }
        for k in 0..3 {
            self.replace_vertex(corner[k], iv, &[tan_i[k]]);
        }
        for k in 0..3 {
            let bb: Vec<usize> = arcs[k].iter().map(|q| { self.pos.push(*q); self.pos.len() - 1 }).collect();
            self.replace_vertex(corner[k], ws[k], &[bb[0]]);
            self.replace_vertex(f2s[k], ws[k], &[bb[n]]);
            if let Some(e) = ends[k] {
                self.replace_vertex(e, ws[k], &bb);
            }
            for j in 0..n {
                self.idx.push(vec![bb[j], vrows[k][j], vrows[k][j + 1], bb[j + 1]]);
            }
        }
        let corner_arc = |i: usize, j: usize| -> Vec<usize> {
            for row in &vrows {
                if row[0] == tan_i[i] && row[row.len() - 1] == tan_i[j] {
                    return row.clone();
                }
                if row[0] == tan_i[j] && row[row.len() - 1] == tan_i[i] {
                    return row.iter().rev().copied().collect();
                }
            }
            vec![]
        };
        let (ab, ac, bc) = (corner_arc(0, 1), corner_arc(0, 2), corner_arc(1, 2));
        let r = rs[0];
        let unit = |k: usize| centre.map(|c| (self.pos[tan_i[k]] - c) / r).unwrap_or(DVec3::ZERO);
        let (pa, pb, pc) = (unit(0), unit(1), unit(2));
        let mut grid: Vec<Vec<usize>> = Vec::new();
        for p in 0..=n {
            let mut row = Vec::new();
            for j in 0..=p {
                if j == 0 {
                    row.push(ab[p]);
                } else if j == p {
                    row.push(ac[p]);
                } else if p == n {
                    row.push(bc[j]);
                } else {
                    let q = (pa * (n - p) as f64 + pb * (p - j) as f64 + pc * j as f64).normalize();
                    self.pos.push(centre.unwrap_or(p0) + q * r);
                    row.push(self.pos.len() - 1);
                }
            }
            grid.push(row);
        }
        let first = self.idx.len();
        for p in 0..n {
            for j in 0..=p {
                self.idx.push(vec![grid[p][j], grid[p + 1][j], grid[p + 1][j + 1]]);
                if j < p {
                    self.idx.push(vec![grid[p][j], grid[p + 1][j + 1], grid[p][j + 1]]);
                }
            }
        }
        let q = self.normal(first).unwrap_or(DVec3::ZERO);
        let sign = match centre {
            Some(c) => q.dot(self.pos[self.idx[first][0]] - c),
            None => q.dot(p0 - self.pos[self.idx[first][0]]),
        };
        if (sign < 0.0) == convexes[0] {
            for f in first..self.idx.len() {
                self.idx[f].reverse();
            }
        }
        Ok(())
    }

    /// La arista más cercana a p entre dos caras que no están casi en un plano: [a, b]
    pub fn nearest_edge(&self, p: DVec3) -> Option<[DVec3; 2]> {
        let mut best: Option<(f64, [DVec3; 2])> = None;
        for ((a, b), fs) in &self.edges {
            if fs.len() != 2 {
                continue;
            }
            let (Some(n1), Some(n2)) = (self.normal(fs[0]), self.normal(fs[1])) else { continue };
            if n1.dot(n2).abs() > MIN_ANGLE.to_radians().cos() {
                continue;
            }
            let (pa, pb) = (self.pos[*a], self.pos[*b]);
            let v = pb - pa;
            let l2 = v.dot(v);
            let dist = if l2 == 0.0 { p.distance(pa) } else { p.distance(pa + v * ((p - pa).dot(v) / l2).clamp(0.0, 1.0)) };
            if best.is_none_or(|b| dist < b.0) {
                best = Some((dist, [pa, pb]));
            }
        }
        best.map(|b| b.1)
    }

    /// Las caras tras el cambio: las primeras en lugar de las viejas (conservando su aspecto), las nuevas después
    pub fn faces(&self) -> Vec<Vec<DVec3>> {
        self.idx.iter().map(|ix| ix.iter().map(|&k| self.pos[k]).collect()).collect()
    }
}
