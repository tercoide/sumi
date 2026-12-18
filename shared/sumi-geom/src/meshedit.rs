//! Edición de mallas (`MeshEdit`): Unir, Soldar, LoopCut y Subdividir Catmull-Clark sobre las caras de una MESH, con los
//! vértices unidos por posición (0,01 mm); cada cara nueva lleva el acabado y la textura de la cara de donde viene. Las
//! diagonales ocultas (`Face.wireframe`) no se conservan: el archivo no las guarda.

use std::collections::HashMap;

use glam::DVec3;

use crate::imprint::Look;

pub const MAX_FACES: usize = 200_000;

/// Una malla por índices.
#[derive(Clone, Debug, Default)]
pub struct Indexed {
    pub pos: Vec<DVec3>,
    pub idx: Vec<Vec<usize>>,
    pub looks: Vec<Look>,
    keys: HashMap<[i64; 3], usize>,
}

fn key(p: DVec3) -> [i64; 3] {
    [(p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64]
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

impl Indexed {
    fn add(&mut self, p: DVec3) -> usize {
        let k = key(p);
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }

    pub fn find(&self, p: DVec3) -> Option<usize> {
        self.keys.get(&key(p)).copied()
    }

    /// `LoadMesh`: se descartan las caras con vértices repetidos, se omiten las de menos de tres vértices.
    pub fn load(faces: &[Vec<DVec3>], looks: &[Look]) -> Indexed {
        let mut m = Indexed::default();
        for (f, face) in faces.iter().enumerate() {
            let mut a: Vec<usize> = Vec::new();
            for p in face {
                let k = m.add(*p);
                if a.last() != Some(&k) {
                    a.push(k);
                }
            }
            while a.len() > 1 && a.last() == a.first() {
                a.pop();
            }
            if a.len() < 3 {
                continue;
            }
            m.idx.push(a);
            m.looks.push(looks.get(f).cloned().unwrap_or_default());
        }
        m
    }

    pub fn faces(&self) -> (Vec<Vec<DVec3>>, Vec<Look>) {
        (self.idx.iter().map(|f| f.iter().map(|&k| self.pos[k]).collect()).collect(), self.looks.clone())
    }

    fn edge_faces(&self) -> HashMap<(usize, usize), Vec<usize>> {
        let mut e: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (i, f) in self.idx.iter().enumerate() {
            for j in 0..f.len() {
                e.entry(pair(f[j], f[(j + 1) % f.len()])).or_default().push(i);
            }
        }
        e
    }
}

/// Lo que hizo un Soldar.
#[derive(Debug, Default, PartialEq)]
pub struct Welded {
    pub welded: usize,
    pub dropped: usize,
}

/// `Join`: las caras de las otras en la primera (una cara sin textura de una malla que la tiene la lleva).
/// Cada malla es (caras, aspectos, la textura de la entidad).
pub fn join(first: (&[Vec<DVec3>], &[Look], &str), others: &[(&[Vec<DVec3>], &[Look], &str)]) -> (Vec<Vec<DVec3>>, Vec<Look>) {
    let mut faces = first.0.to_vec();
    let mut looks: Vec<Look> = (0..faces.len()).map(|i| first.1.get(i).cloned().unwrap_or_default()).collect();
    for (f, l, tex) in others {
        for (i, face) in f.iter().enumerate() {
            let mut look = l.get(i).cloned().unwrap_or_default();
            if look.1.is_empty() && !tex.is_empty() && *tex != first.2 {
                look.1 = tex.to_string();
            }
            faces.push(face.clone());
            looks.push(look);
        }
    }
    (faces, looks)
}

/// `Weld`: los vértices más cerca que `dist` pasan a ser el primero de su grupo (sin promediar: las caras quedan planas), las
/// caras que quedan sin área se van, y las que quedan una sobre otra se van de a pares.
pub fn weld(m: &Indexed, dist: f64) -> Result<(Indexed, Welded), String> {
    if dist < 0.0 {
        return Err("The distance must not be negative".into());
    }
    let dist = dist.max(1e-5);
    let n = m.pos.len();
    let mut map = vec![0usize; n];
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut reps = 0;
    for i in 0..n {
        let p = m.pos[i];
        let c = [(p.x / dist).floor() as i64, (p.y / dist).floor() as i64, (p.z / dist).floor() as i64];
        let mut rep = None;
        'find: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(cell) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                        for &k in cell {
                            if (m.pos[k] - p).length_squared() <= dist * dist {
                                rep = Some(k);
                                break 'find;
                            }
                        }
                    }
                }
            }
        }
        let r = rep.unwrap_or_else(|| {
            reps += 1;
            grid.entry(c).or_default().push(i);
            i
        });
        map[i] = r;
    }
    let mut idx: Vec<Vec<usize>> = Vec::new();
    let mut looks: Vec<Look> = Vec::new();
    for (i, f) in m.idx.iter().enumerate() {
        let mut a: Vec<usize> = Vec::new();
        for &v in f {
            let k = map[v];
            if a.last() != Some(&k) {
                a.push(k);
            }
        }
        while a.len() > 1 && a.last() == a.first() {
            a.pop();
        }
        if a.len() < 3 {
            continue;
        }
        idx.push(a);
        looks.push(m.looks[i].clone());
    }
    // las caras con los mismos vértices están una sobre otra: ambas se van (de a pares; una tercera queda)
    let mut keep = vec![true; idx.len()];
    let mut same: HashMap<Vec<usize>, usize> = HashMap::new();
    for i in 0..idx.len() {
        let mut s = idx[i].clone();
        s.sort_unstable();
        if let Some(j) = same.remove(&s) {
            keep[i] = false;
            keep[j] = false;
        } else {
            same.insert(s, i);
        }
    }
    let (mut idx2, mut looks2) = (Vec::new(), Vec::new());
    for i in 0..idx.len() {
        if keep[i] {
            idx2.push(idx[i].clone());
            looks2.push(looks[i].clone());
        }
    }
    if idx2.is_empty() {
        return Err("Nothing would be left of the mesh".into());
    }
    let out = Welded { welded: n - reps, dropped: m.idx.len() - idx2.len() };
    // sólo las posiciones en uso, otra vez por posición
    let faces: Vec<Vec<DVec3>> = idx2.iter().map(|f| f.iter().map(|&k| m.pos[k]).collect()).collect();
    Ok((Indexed::load(&faces, &looks2), out))
}

fn seg_dist(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    let d = b - a;
    let l = d.length_squared();
    let t = if l > 1e-20 { ((p - a).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
    (a + d * t - p).length()
}

/// `NearestEdge`: la arista de la malla más cercana a `p`.
pub fn nearest_edge(m: &Indexed, p: DVec3) -> Option<(DVec3, DVec3)> {
    let mut best: Option<(f64, (DVec3, DVec3))> = None;
    for f in &m.idx {
        for j in 0..f.len() {
            let (a, b) = (m.pos[f[j]], m.pos[f[(j + 1) % f.len()]]);
            let d = seg_dist(p, a, b);
            if best.as_ref().is_none_or(|x| d < x.0) {
                best = Some((d, (a, b)));
            }
        }
    }
    best.map(|x| x.1)
}

/// Lo que hizo un LoopCut.
#[derive(Debug, Default, PartialEq)]
pub struct Cut {
    pub faces: usize,
    pub closed: bool,
    /// Las líneas de corte, dos puntos cada una.
    pub preview: Vec<(DVec3, DVec3)>,
}

/// `LoopCut`: desde la arista a-b, la fila de cuadriláteros que la cruzan se corta con `cuts` cortes parejos (uno: en `at`
/// desde a, 0..1), hasta que vuelve, llega a un borde o a una cara que no tiene cuatro lados. `dry`: el resultado es sólo la vista previa.
pub fn loop_cut(m: &Indexed, pa: DVec3, pb: DVec3, cuts: usize, at: f64, dry: bool) -> Result<(Indexed, Cut), String> {
    if !(1..=100).contains(&cuts) {
        return Err("The cuts must be between 1 and 100".into());
    }
    if cuts == 1 && (at <= 0.0 || at >= 1.0) {
        return Err("The cut must be between the ends of the edge: over 0 and under 1".into());
    }
    let (ia, ib) = match (m.find(pa), m.find(pb)) {
        (Some(a), Some(b)) if a != b => (a, b),
        _ => return Err("Those points are not the ends of an edge of the mesh".into()),
    };
    let edges = m.edge_faces();
    let Some(start) = edges.get(&pair(ia, ib)) else { return Err("Those points are not the ends of an edge of the mesh".into()) };
    let mut ring: Vec<usize> = Vec::new();
    let mut inn: Vec<[usize; 4]> = Vec::new(); // entering edge (u, v), leaving edge (x, w)
    let mut done = vec![false; m.idx.len()];
    let mut closed = false;
    for dir in 0..2 {
        if dir >= start.len() {
            break;
        }
        let mut face = Some(start[dir]);
        let (mut u, mut v) = (ia, ib);
        while let Some(f) = face {
            if done[f] {
                if dir == 0 && !ring.is_empty() && f == ring[0] {
                    closed = true;
                }
                break;
            }
            let idx = &m.idx[f];
            if idx.len() != 4 {
                break;
            }
            let Some(k) = idx.iter().position(|&x| x == u) else { break };
            let (w, x) = if idx[(k + 1) % 4] == v { (idx[(k + 2) % 4], idx[(k + 3) % 4]) } else { (idx[(k + 2) % 4], idx[(k + 1) % 4]) };
            done[f] = true;
            if dir == 0 {
                ring.push(f);
                inn.push([u, v, x, w]);
            } else {
                ring.insert(0, f);
                inn.insert(0, [u, v, x, w]);
            }
            let fs = &edges[&pair(x, w)];
            face = if fs.len() == 2 { fs.iter().copied().find(|&k| k != f) } else { None };
            u = x;
            v = w;
        }
        if closed {
            break;
        }
    }
    if ring.is_empty() {
        return Err("No four-sided face crosses that edge".into());
    }
    let mut out = m.clone();
    out.keys.clear();
    // los puntos nuevos de cada arista cruzada, desde su u
    let mut split: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for r in &inn {
        for j in 0..2 {
            let (u, v) = (r[j * 2], r[j * 2 + 1]);
            if split.contains_key(&(u, v)) {
                continue;
            }
            let mut pts = Vec::new();
            for c in 1..=cuts {
                let t = if cuts == 1 { at } else { c as f64 / (cuts + 1) as f64 };
                out.pos.push(m.pos[u] + (m.pos[v] - m.pos[u]) * t);
                pts.push(out.pos.len() - 1);
            }
            let mut rev = pts.clone();
            rev.reverse();
            split.insert((u, v), pts);
            split.insert((v, u), rev);
        }
    }
    let mut cut = Cut { faces: ring.len(), closed, preview: Vec::new() };
    for r in &inn {
        let (p1, p2) = (&split[&(r[0], r[1])], &split[&(r[2], r[3])]);
        for c in 0..cuts {
            cut.preview.push((out.pos[p1[c]], out.pos[p2[c]]));
        }
    }
    if dry {
        return Ok((m.clone(), cut));
    }
    let (mut idx, mut looks) = (Vec::new(), Vec::new());
    for (i, f) in m.idx.iter().enumerate() {
        match ring.iter().position(|&x| x == i) {
            None => {
                let mut q = Vec::new();
                for j in 0..f.len() {
                    let (u, v) = (f[j], f[(j + 1) % f.len()]);
                    q.push(u);
                    if let Some(p) = split.get(&(u, v)) {
                        q.extend(p);
                    }
                }
                idx.push(q);
                looks.push(m.looks[i].clone());
            }
            Some(k) => {
                let [u, v, x, w] = inn[k];
                let fwd = f[(f.iter().position(|&a| a == u).unwrap_or(0) + 1) % 4] == v;
                let mut s1 = vec![u];
                s1.extend(&split[&(u, v)]);
                s1.push(v);
                let mut s2 = vec![x];
                s2.extend(&split[&(x, w)]);
                s2.push(w);
                for j in 0..s1.len() - 1 {
                    let mut q = vec![s1[j], s1[j + 1], s2[j + 1], s2[j]];
                    if !fwd {
                        q.reverse();
                    }
                    idx.push(q);
                    looks.push(m.looks[i].clone());
                }
            }
        }
    }
    out.idx = idx;
    out.looks = looks;
    Ok((out, cut))
}

/// Un nivel de Catmull-Clark: la malla pasa a ser todo cuadriláteros.
fn one_level(m: &Indexed) -> Indexed {
    let nv = m.pos.len();
    let nf = m.idx.len();
    let fp: Vec<DVec3> = m.idx.iter().map(|f| f.iter().map(|&k| m.pos[k]).sum::<DVec3>() / f.len() as f64).collect();
    let mut edge_of: HashMap<(usize, usize), usize> = HashMap::new();
    let (mut ea, mut eb, mut en, mut esum): (Vec<usize>, Vec<usize>, Vec<usize>, Vec<DVec3>) = Default::default();
    let mut vn = vec![0usize; nv];
    let mut vf = vec![DVec3::ZERO; nv];
    for (i, f) in m.idx.iter().enumerate() {
        for j in 0..f.len() {
            let (a, b) = (f[j], f[(j + 1) % f.len()]);
            let k = pair(a, b);
            let e = *edge_of.entry(k).or_insert_with(|| {
                ea.push(a);
                eb.push(b);
                en.push(0);
                esum.push(DVec3::ZERO);
                ea.len() - 1
            });
            en[e] += 1;
            esum[e] += fp[i];
            vn[a] += 1;
            vf[a] += fp[i];
        }
    }
    let mut ve = vec![0usize; nv];
    let mut vb = vec![0usize; nv];
    let mut vm = vec![DVec3::ZERO; nv];
    let mut vbs = vec![DVec3::ZERO; nv];
    for e in 0..ea.len() {
        let (a, b) = (ea[e], eb[e]);
        let (p, q) = (m.pos[a], m.pos[b]);
        let mid = (p + q) / 2.0;
        ve[a] += 1;
        ve[b] += 1;
        vm[a] += mid;
        vm[b] += mid;
        if en[e] != 2 {
            vb[a] += 1;
            vb[b] += 1;
            vbs[a] += q;
            vbs[b] += p;
        }
    }
    let mut pos = Vec::with_capacity(nv + ea.len() + nf);
    for i in 0..nv {
        let p = m.pos[i];
        pos.push(if ve[i] == 0 {
            p
        } else if vb[i] == 2 {
            0.75 * p + 0.125 * vbs[i]
        } else if vb[i] > 0 {
            p
        } else {
            let n = ve[i] as f64;
            let k = vn[i].max(1) as f64;
            (vf[i] / k + 2.0 * vm[i] / n + (n - 3.0) * p) / n
        });
    }
    for e in 0..ea.len() {
        let (p, q) = (m.pos[ea[e]], m.pos[eb[e]]);
        pos.push(if en[e] == 2 { (p + q + esum[e]) / 4.0 } else { (p + q) / 2.0 });
    }
    pos.extend(fp.iter().copied());
    let (mut idx, mut looks) = (Vec::new(), Vec::new());
    for (i, f) in m.idx.iter().enumerate() {
        let n = f.len();
        let fe: Vec<usize> = (0..n).map(|j| edge_of[&pair(f[j], f[(j + 1) % n])]).collect();
        for j in 0..n {
            idx.push(vec![f[j], nv + fe[j], nv + ea.len() + i, nv + fe[(j + n - 1) % n]]);
            looks.push(m.looks[i].clone());
        }
    }
    Indexed { pos, idx, looks, keys: HashMap::new() }
}

/// `Subdivide`: Catmull-Clark, `levels` 1..5; el resultado en triángulos por la diagonal más corta.
pub fn subdivide(m: &Indexed, levels: usize) -> Result<Indexed, String> {
    if !(1..=5).contains(&levels) {
        return Err("The levels must be between 1 and 5".into());
    }
    let corners: usize = m.idx.iter().map(Vec::len).sum();
    let n = corners * 4usize.pow(levels as u32 - 1);
    if n > MAX_FACES {
        return Err(format!("That would make {} faces: too many (at most {})", n * 2, MAX_FACES * 2));
    }
    let mut cur = m.clone();
    for _ in 0..levels {
        cur = one_level(&cur);
    }
    let (mut idx, mut looks) = (Vec::new(), Vec::new());
    for (i, f) in cur.idx.iter().enumerate() {
        if f.len() != 4 {
            idx.push(f.clone());
            looks.push(cur.looks[i].clone());
            continue;
        }
        let d = |a: usize, b: usize| (cur.pos[f[a]] - cur.pos[f[b]]).length_squared();
        if d(0, 2) <= d(1, 3) {
            idx.push(vec![f[0], f[1], f[2]]);
            idx.push(vec![f[0], f[2], f[3]]);
        } else {
            idx.push(vec![f[0], f[1], f[3]]);
            idx.push(vec![f[1], f[2], f[3]]);
        }
        looks.push(cur.looks[i].clone());
        looks.push(cur.looks[i].clone());
    }
    cur.idx = idx;
    cur.looks = looks;
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Indexed {
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        let faces = vec![
            vec![p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)],
            vec![p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)],
            vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)],
            vec![p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)],
            vec![p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)],
            vec![p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)],
        ];
        Indexed::load(&faces, &[])
    }

    fn closed(m: &Indexed) -> bool {
        m.edge_faces().values().all(|f| f.len() == 2)
    }

    #[test]
    fn a_loop_cut_around_a_cube_adds_four_faces_and_stays_closed() {
        let m = cube();
        let (o, c) = loop_cut(&m, DVec3::ZERO, DVec3::Z, 1, 0.5, false).unwrap();
        assert_eq!(c.faces, 4);
        assert!(c.closed);
        assert_eq!(o.idx.len(), 6 + 4);
        let (faces, _) = o.faces();
        let o2 = Indexed::load(&faces, &o.looks);
        assert!(closed(&o2));
        assert_eq!(c.preview.len(), 4);
        assert!(loop_cut(&m, DVec3::ZERO, DVec3::new(1., 1., 1.), 1, 0.5, false).is_err());
    }

    #[test]
    fn subdividing_a_cube_makes_a_smaller_closed_mesh() {
        let m = cube();
        let s = subdivide(&m, 1).unwrap();
        assert_eq!(s.idx.len(), 6 * 4 * 2);
        assert!(closed(&s));
        // Catmull-Clark tira de las esquinas hacia adentro: (1/3 del camino) la esquina (0,0,0) pasa a (1/9...)
        let c = s.pos[0];
        assert!((c.x - 2.0 / 9.0).abs() < 1e-9 && (c.y - 2.0 / 9.0).abs() < 1e-9, "{c:?}");
        assert!(subdivide(&m, 6).is_err());
    }

    #[test]
    fn welding_two_touching_boxes_removes_the_wall_between_them() {
        let a = cube();
        let (fa, la) = a.faces();
        let mut fb = fa.clone();
        for f in &mut fb {
            for p in f.iter_mut() {
                p.x += 1.0;
            }
        }
        let all: Vec<Vec<DVec3>> = fa.iter().chain(fb.iter()).cloned().collect();
        let looks = vec![Look::default(); all.len()];
        let m = Indexed::load(&all, &looks);
        let _ = la;
        let (w, r) = weld(&m, 0.001).unwrap();
        // las dos caras en x = 1 (una de cada caja) se anulan; 12 - 2
        assert_eq!(w.idx.len(), 10);
        assert_eq!(r.dropped, 2);
        // un par de vértices lejanos se suelda con una distancia grande, uno chico no
        let mut near = cube();
        near.pos[0] += DVec3::new(0.0004, 0.0, 0.0);
        assert_eq!(weld(&near, 0.001).unwrap().1.welded, 0);
        assert!(weld(&near, -1.0).is_err());
    }
}
