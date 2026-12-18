//! Cortar por un plano (`MeshCut`, el recorte 3D, Cmd CUT): el plano pasa por `base` con normal n; s = (p - base)·n. El lado
//! que se conserva es `side` (+1: s > 0, adonde apunta la normal; -1: s < 0). Sin motor booleano: cada cara de una MESH que
//! cruza el plano se recorta (Sutherland-Hodgman; una cara cóncava cruzada más de una vez se triangula primero), las del
//! otro lado o sobre el plano se van, y las aristas que quedan abiertas sobre el plano se encadenan en lazos que forman la
//! tapa (un lazo dentro de otro es un hueco: un tubo cortado da un anillo, triangulado). La tapa mira al lado quitado, así
//! un sólido cerrado sigue cerrado; si la malla era abierta y el corte no cierra lazos, falta la tapa (`open`). Los vértices
//! se unen por posición (0,01 mm). Una LINE conserva su extremo del lado conservado; una POLYLINE sus tramos de ese lado.

use glam::{DVec2, DVec3};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::imprint::{axes, point_in, Look};

/// Un vértice más cerca que esto del plano está sobre él, m
const EPS: f64 = 1e-7;

pub struct Plane {
    base: DVec3,
    n: DVec3,
    side: f64,
}

impl Plane {
    pub fn new(base: DVec3, normal: DVec3, side: i32) -> Option<Plane> {
        Some(Plane { base, n: normal.try_normalize()?, side: if side < 0 { -1.0 } else { 1.0 } })
    }

    fn s(&self, p: DVec3) -> f64 {
        (p - self.base).dot(self.n)
    }

    /// s en el lado conservado: >= -EPS queda
    fn d(&self, p: DVec3) -> f64 {
        self.s(p) * self.side
    }

    fn cut_point(&self, a: DVec3, b: DVec3) -> DVec3 {
        let t = self.s(a) / (self.s(a) - self.s(b));
        a + (b - a) * t
    }

    /// Dónde yacen los puntos: -1 todos en s <= 0, +1 todos en s >= 0, 0 cruzado, 2 todos sobre el plano
    pub fn side_of(&self, pts: &[DVec3]) -> i32 {
        let (mut neg, mut pos) = (false, false);
        for p in pts {
            let s = self.s(*p);
            neg |= s < -EPS;
            pos |= s > EPS;
        }
        match (neg, pos) {
            (true, true) => 0,
            (true, false) => -1,
            (false, true) => 1,
            _ => 2,
        }
    }

    /// Los puntos de una LINE con su extremo del lado quitado movido al plano
    pub fn cut_line(&self, a: DVec3, b: DVec3) -> [DVec3; 2] {
        let c = self.cut_point(a, b);
        if self.d(a) < 0.0 { [c, b] } else { [a, c] }
    }

    /// Los tramos de una POLYLINE del lado conservado (cada uno abierto)
    pub fn cut_polyline(&self, pts: &[DVec3], closed: bool) -> Vec<Vec<DVec3>> {
        let n = pts.len();
        let start = if closed { (0..n).find(|&i| self.d(pts[i]) < -EPS).unwrap_or(0) } else { 0 };
        let mut runs: Vec<Vec<DVec3>> = Vec::new();
        let mut open_run = false;
        let last = if closed { n } else { n - 1 };
        for i in 0..last {
            let (a, b) = (pts[(start + i) % n], pts[(start + i + 1) % n]);
            if self.d(a) >= -EPS {
                if !open_run {
                    runs.push(vec![a]);
                    open_run = true;
                }
                if self.d(b) >= -EPS {
                    runs.last_mut().unwrap().push(b);
                } else {
                    if self.d(a).abs() > EPS {
                        let c = self.cut_point(a, b);
                        runs.last_mut().unwrap().push(c);
                    }
                    open_run = false;
                }
            } else if self.d(b) >= -EPS {
                let mut r = Vec::new();
                if self.d(b).abs() > EPS {
                    r.push(self.cut_point(a, b));
                }
                r.push(b);
                runs.push(r);
                open_run = true;
            }
        }
        runs.retain(|r| r.len() >= 2);
        runs
    }
}

struct Cut<'a> {
    pl: &'a Plane,
    pos: Vec<DVec3>,
    keys: HashMap<(i64, i64, i64), usize>,
    out: Vec<Vec<usize>>,
    looks: Vec<Look>,
    border: HashSet<(usize, usize)>,
    open: bool,
}

impl Cut<'_> {
    fn add_pos(&mut self, p: DVec3) -> usize {
        let k = ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }

    fn normal(&self, ix: &[usize]) -> Option<DVec3> {
        let mut n = DVec3::ZERO;
        for j in 0..ix.len() {
            let (p, q) = (self.pos[ix[j]], self.pos[ix[(j + 1) % ix.len()]]);
            n += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
        }
        (n.length() >= 1e-12).then(|| n.normalize())
    }

    fn d(&self, i: usize) -> f64 {
        self.pl.d(self.pos[i])
    }

    fn face(&mut self, ix: Vec<usize>, look: &Look) {
        let n_in = ix.iter().filter(|&&i| self.d(i) > EPS).count();
        let n_out = ix.iter().filter(|&&i| self.d(i) < -EPS).count();
        if n_in == 0 {
            return;
        }
        if n_out == 0 {
            self.out.push(ix);
            self.looks.push(look.clone());
            return;
        }
        // cuántas veces sale del lado conservado: más de una en una cara cóncava -> triángulos
        let mut prev_out = self.d(*ix.last().unwrap()) < -EPS;
        let mut runs = 0;
        for &i in &ix {
            if self.d(i) < -EPS {
                if !prev_out {
                    runs += 1;
                }
                prev_out = true;
            } else if self.d(i) > EPS {
                prev_out = false;
            }
        }
        if runs > 1 { self.triangulated(&ix, look) } else { self.clip(&ix, look) }
    }

    fn clip(&mut self, ix: &[usize], look: &Look) {
        let mut out: Vec<usize> = Vec::new();
        let n = ix.len();
        for j in 0..n {
            let (a, b) = (ix[j], ix[(j + 1) % n]);
            let (da, db) = (self.d(a), self.d(b));
            let (ina, inb) = (da >= -EPS, db >= -EPS);
            if ina {
                out.push(a);
                if !inb && da.abs() > EPS {
                    let c = self.pl.cut_point(self.pos[a], self.pos[b]);
                    let c = self.add_pos(c);
                    out.push(c);
                }
            } else if inb && db.abs() > EPS {
                let c = self.pl.cut_point(self.pos[a], self.pos[b]);
                let c = self.add_pos(c);
                out.push(c);
            }
        }
        let mut j = out.len();
        while j > 0 {
            j -= 1;
            if out.len() < 2 {
                break;
            }
            if out[j] == out[(j + 1) % out.len()] {
                out.remove(j);
            }
        }
        if out.len() >= 3 {
            self.out.push(out);
            self.looks.push(look.clone());
        }
    }

    fn triangulated(&mut self, ix: &[usize], look: &Look) {
        let Some(n) = self.normal(ix) else { return };
        let f2: Vec<DVec2> = ix
            .iter()
            .map(|&i| {
                let p = self.pos[i];
                if n.x.abs() >= n.y.abs() && n.x.abs() >= n.z.abs() {
                    DVec2::new(p.y, p.z)
                } else if n.y.abs() >= n.z.abs() {
                    DVec2::new(p.z, p.x)
                } else {
                    DVec2::new(p.x, p.y)
                }
            })
            .collect();
        let (_, tris) = crate::builder::triangulate(&f2, &[]);
        for t in tris {
            let mut tri = [ix[t[0]], ix[t[1]], ix[t[2]]];
            if self.normal(&tri).is_some_and(|m| m.dot(n) < 0.0) {
                tri.swap(1, 2);
            }
            self.clip(&tri, look);
        }
    }

    fn cap(&mut self, look: &Look) {
        let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
        let mut count: HashMap<(usize, usize), usize> = HashMap::new();
        for f in &self.out {
            for j in 0..f.len() {
                *count.entry(pair(f[j], f[(j + 1) % f.len()])).or_default() += 1;
            }
        }
        // los vértices en el borde del plano y sus vecinos allí, en el orden en que se encuentran
        let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut order: Vec<usize> = Vec::new();
        for f in &self.out {
            for j in 0..f.len() {
                let (p, q) = (f[j], f[(j + 1) % f.len()]);
                if count[&pair(p, q)] != 1 || self.d(p).abs() > EPS || self.d(q).abs() > EPS {
                    continue;
                }
                for (x, y) in [(p, q), (q, p)] {
                    if !next.contains_key(&x) {
                        order.push(x);
                    }
                    next.entry(x).or_default().push(y);
                }
            }
        }
        if next.is_empty() {
            return;
        }
        for f in &self.out {
            for j in 0..f.len() {
                let (p, q) = (f[j], f[(j + 1) % f.len()]);
                if next.contains_key(&p) && next.contains_key(&q) && count[&pair(p, q)] == 1 {
                    self.border.insert((p, q));
                }
            }
        }
        if next.values().any(|v| v.len() != 2) {
            self.open = true;
            return;
        }
        let mut used: HashSet<usize> = HashSet::new();
        let mut loops: Vec<Vec<usize>> = Vec::new();
        for &start in &order {
            if used.contains(&start) {
                continue;
            }
            let mut lp = vec![start];
            used.insert(start);
            let (mut prev, mut cur) = (start, next[&start][0]);
            while cur != start {
                if used.contains(&cur) {
                    self.open = true;
                    return;
                }
                lp.push(cur);
                used.insert(cur);
                let nx = if next[&cur][0] == prev { next[&cur][1] } else { next[&cur][0] };
                prev = cur;
                cur = nx;
            }
            if lp.len() >= 3 {
                loops.push(lp);
            }
        }
        self.cap_loops(&loops, look);
    }

    fn cap_loops(&mut self, loops: &[Vec<usize>], look: &Look) {
        let (ax, ay) = axes(self.pl.n);
        let l2: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&k| DVec2::new(self.pos[k].dot(ax), self.pos[k].dot(ay))).collect()).collect();
        let area = |c: &[DVec2]| {
            let mut a = 0.0;
            for i in 0..c.len() {
                let (p, q) = (c[i], c[(i + 1) % c.len()]);
                a += p.x * q.y - q.x * p.y;
            }
            (a / 2.0).abs()
        };
        let mut depth = vec![0usize; loops.len()];
        let mut parent: Vec<Option<usize>> = vec![None; loops.len()];
        for i in 0..loops.len() {
            for k in 0..loops.len() {
                if k == i || !point_in(&l2[k], l2[i][0]) {
                    continue;
                }
                depth[i] += 1;
                parent[i] = match parent[i] {
                    None => Some(k),
                    Some(b) if area(&l2[k]) < area(&l2[b]) => Some(k),
                    x => x,
                };
            }
        }
        let out_dir = -self.pl.n * self.pl.side;
        let first = self.out.len();
        for i in 0..loops.len() {
            if depth[i] % 2 == 1 {
                continue;
            }
            let holes: Vec<usize> = (0..loops.len()).filter(|&k| parent[k] == Some(i) && depth[k] == depth[i] + 1).collect();
            if holes.is_empty() {
                let mut ix = loops[i].clone();
                let Some(n) = self.normal(&ix) else { continue };
                if n.dot(out_dir) < 0.0 {
                    ix.reverse();
                }
                self.out.push(ix);
                self.looks.push(look.clone());
            } else {
                let hole_pts: Vec<Vec<DVec2>> = holes.iter().map(|&h| l2[h].clone()).collect();
                let all: Vec<usize> = std::iter::once(i).chain(holes.iter().copied()).flat_map(|k| loops[k].clone()).collect();
                let (_, tris) = crate::builder::triangulate(&l2[i], &hole_pts);
                for t in tris {
                    let mut tri = vec![all[t[0]], all[t[1]], all[t[2]]];
                    if self.normal(&tri).is_some_and(|m| m.dot(out_dir) < 0.0) {
                        tri.swap(1, 2);
                    }
                    self.out.push(tri);
                    self.looks.push(look.clone());
                }
            }
        }
        // si una cara de la tapa recorre una arista de borde en el mismo sentido que su vecina, las caras de la malla miran hacia adentro: la tapa también
        let flip = (first..self.out.len()).any(|f| {
            let ix = &self.out[f];
            (0..ix.len()).any(|j| self.border.contains(&(ix[j], ix[(j + 1) % ix.len()])))
        });
        if flip {
            for f in first..self.out.len() {
                self.out[f].reverse();
            }
        }
    }
}

/// Las caras de una MESH cortadas, conservando el lado del plano: las caras que quedan con sus aspectos (la tapa toma
/// `cap_look`), y si la tapa no pudo cerrar
pub fn cut_mesh(pl: &Plane, faces: &[Vec<DVec3>], looks: &[Look], cap_look: &Look) -> (Vec<Vec<DVec3>>, Vec<Look>, bool) {
    let mut c = Cut { pl, pos: Vec::new(), keys: HashMap::new(), out: Vec::new(), looks: Vec::new(), border: HashSet::new(), open: false };
    for (i, f) in faces.iter().enumerate() {
        let mut ix: Vec<usize> = Vec::new();
        for p in f {
            let k = c.add_pos(*p);
            if ix.last() != Some(&k) {
                ix.push(k);
            }
        }
        while ix.len() > 1 && ix.last() == ix.first() {
            ix.pop();
        }
        if ix.len() < 3 {
            continue;
        }
        let look = looks.get(i).cloned().unwrap_or_default();
        c.face(ix, &look);
    }
    c.cap(cap_look);
    let faces = c.out.iter().map(|ix| ix.iter().map(|&k| c.pos[k]).collect()).collect();
    (faces, c.looks, c.open)
}
