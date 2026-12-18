//! Estirar por un plano de corte (`MeshStretch`, Cmd STRETCH): el plano pasa por `base`, perpendicular al eje unitario a.
//! Con d > 0 todo lo que está más allá (s = (p - base)·a > 0) se mueve v = d·a y el corte se extruye para llenar el hueco:
//! cada cara que cruza el plano se corta allí, su parte de más allá se mueve, y entre ellas hay un paralelogramo (siempre plano).
//! Si v yace en el plano de la cara el paralelogramo es parte de la cara (una caja estirada conserva 6 caras); si no es una
//! cara nueva. Las aristas sobre el plano entre una cara que se mueve y una que queda tienen su propio paralelogramo. Así la
//! malla sigue cerrada y toda cara plana. Con d < 0 se quita la franja 0 < s < |d|: lo que está más allá de |d| vuelve
//! |d|, sólo si la franja es una extrusión a lo largo del eje (ningún vértice adentro, las aristas que la cruzan paralelas al
//! eje). Una cara cóncava cruzada más de dos veces que no es plana como un todo se triangula primero. Las polilíneas
//! siguen la misma regla (un círculo estirado pasa a ser una ranura).

use glam::{DVec2, DVec3};
use std::collections::HashMap;

/// Un vértice más cerca que esto del plano está sobre él, m
const EPS: f64 = 1e-7;
/// Una cara con |n·a| menor que esto contiene el eje
const PARALLEL: f64 = 1e-6;

pub struct Stretch {
    base: DVec3,
    axis: DVec3,
    dist: f64,
    v: DVec3,
    pos: Vec<DVec3>,
    keys: HashMap<(i64, i64, i64), usize>,
    /// Puntos hechos por el corte (se quitan si quedan alineados), en el orden en que se hicieron
    new: Vec<usize>,
    idx: Vec<Vec<usize>>,
    out: Vec<Vec<usize>>,
    out_src: Vec<Option<usize>>,
    src: Option<usize>,
    stat: Option<HashMap<(usize, usize), usize>>,
    moving_edges: Vec<(usize, usize, usize)>,
}

impl Stretch {
    pub fn new(base: DVec3, axis: DVec3, dist: f64) -> Option<Stretch> {
        let a = axis.try_normalize()?;
        Some(Stretch { base, axis: a, dist, v: a * dist, pos: Vec::new(), keys: HashMap::new(), new: Vec::new(), idx: Vec::new(), out: Vec::new(), out_src: Vec::new(), src: None, stat: None, moving_edges: Vec::new() })
    }

    fn s(&self, p: DVec3) -> f64 {
        (p - self.base).dot(self.axis)
    }

    /// Lo que se mueve: con d > 0 lo que está más allá del plano; con d < 0 lo que está más allá de la franja
    pub fn moves(&self, p: DVec3) -> bool {
        if self.dist > 0.0 { self.s(p) > EPS } else { self.s(p) >= -self.dist - EPS }
    }

    /// Con d < 0, dentro de la franja quitada
    pub fn inside(&self, p: DVec3) -> bool {
        self.dist < 0.0 && self.s(p) > EPS && self.s(p) < -self.dist - EPS
    }

    pub fn shift(&self) -> DVec3 {
        self.v
    }

    fn add_pos(&mut self, p: DVec3) -> usize {
        let k = ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }

    fn mark_new(&mut self, k: usize) {
        if !self.new.contains(&k) {
            self.new.push(k);
        }
    }

    fn moved(&mut self, i: usize) -> usize {
        let k = self.add_pos(self.pos[i] + self.v);
        if self.dist > 0.0 {
            self.mark_new(k);
        }
        k
    }

    fn cut_pos(&mut self, i: usize, k: usize) -> usize {
        let (a, b) = (i.min(k), i.max(k));
        let (pa, pb) = (self.pos[a], self.pos[b]);
        let t = self.s(pa) / (self.s(pa) - self.s(pb));
        let c = self.add_pos(pa + (pb - pa) * t);
        self.mark_new(c);
        c
    }

    fn after(&self, i: usize) -> bool {
        self.s(self.pos[i]) > EPS
    }

    fn normal(&self, ix: &[usize]) -> Option<DVec3> {
        let mut n = DVec3::ZERO;
        for j in 0..ix.len() {
            let (p, q) = (self.pos[ix[j]], self.pos[ix[(j + 1) % ix.len()]]);
            n += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
        }
        (n.length() >= 1e-12).then(|| n.normalize())
    }

    fn collinear(&self, a: usize, b: usize, c: usize) -> bool {
        let (u, w) = (self.pos[a] - self.pos[b], self.pos[c] - self.pos[b]);
        let (fu, fw) = (u.length(), w.length());
        if fu < 1e-9 || fw < 1e-9 {
            return true;
        }
        u.cross(w).length() / (fu * fw) < 1e-9 && u.dot(w) < 0.0
    }

    /// d < 0: ningún vértice en la franja, las aristas que la cruzan paralelas al eje
    fn check_strip(&self, faces: &[Vec<usize>], closed: bool) -> Result<(), String> {
        for ix in faces {
            let m = ix.len();
            for j in 0..m {
                let i = ix[j];
                if self.inside(self.pos[i]) {
                    return Err("A vertex is inside the strip that would be removed: shorten less, or move the cut".into());
                }
                if !closed && j == m - 1 {
                    break;
                }
                let k = ix[(j + 1) % m];
                let (si, sk) = (self.s(self.pos[i]), self.s(self.pos[k]));
                if si.min(sk) < EPS && si.max(sk) > -self.dist - EPS {
                    if let Some(d) = (self.pos[k] - self.pos[i]).try_normalize() {
                        if (d.dot(self.axis).abs() - 1.0).abs() > 1e-9 {
                            return Err("The strip that would be removed is not straight along the axis".into());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Los puntos nuevos de una polilínea, o None si nada cambia
    pub fn polyline(&mut self, pts: &[DVec3], closed: bool) -> Result<Option<Vec<DVec3>>, String> {
        let ix: Vec<usize> = pts.iter().map(|p| self.add_pos(*p)).collect();
        let any = pts.iter().any(|p| self.moves(*p));
        if !any && self.dist > 0.0 {
            return Ok(None);
        }
        let m = ix.len();
        let mut out: Vec<usize> = Vec::new();
        if self.dist < 0.0 {
            self.check_strip(std::slice::from_ref(&ix), closed)?;
            if !any {
                return Ok(None);
            }
            for &i in &ix {
                out.push(if self.moves(self.pos[i]) { self.moved(i) } else { i });
            }
        } else {
            for i in 0..m {
                if !closed && i == m - 1 {
                    let o = if self.after(ix[i]) { self.moved(ix[i]) } else { ix[i] };
                    out.push(o);
                    break;
                }
                self.walk_edge(ix[i], ix[(i + 1) % m], &mut out);
            }
        }
        let mut i = out.len();
        while i > 1 {
            i -= 1;
            if out[i] == out[i - 1] {
                out.remove(i);
            }
        }
        if closed && out.len() > 1 && out.last() == out.first() {
            out.pop();
        }
        let mut i = out.len().saturating_sub(1);
        while i > 1 {
            i -= 1;
            if (self.new.contains(&out[i]) || self.dist < 0.0) && self.collinear(out[i - 1], out[i], out[i + 1]) {
                out.remove(i);
            }
        }
        Ok(Some(out.iter().map(|&k| self.pos[k]).collect()))
    }

    /// Las caras de una MESH estiradas (su cara de origen, para su aspecto), o None si nada cambia
    pub fn mesh(&mut self, faces: &[Vec<DVec3>]) -> Result<Option<(Vec<Vec<DVec3>>, Vec<Option<usize>>)>, String> {
        let mut src_of: Vec<usize> = Vec::new();
        for (fi, f) in faces.iter().enumerate() {
            let mut ix: Vec<usize> = Vec::new();
            for p in f {
                let k = self.add_pos(*p);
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
            self.idx.push(ix);
            src_of.push(fi);
        }
        self.orient();
        let mut any = self.pos.iter().any(|p| self.moves(*p));
        if self.dist < 0.0 {
            let idx = self.idx.clone();
            self.check_strip(&idx, true)?;
            if !any {
                return Ok(None);
            }
            self.shorten();
        } else {
            if !any {
                // una cara sobre el plano mirando a lo largo del eje también se mueve
                any = (0..self.idx.len()).any(|f| self.idx[f].iter().all(|&i| self.s(self.pos[i]).abs() <= EPS) && self.normal(&self.idx[f]).is_some_and(|n| n.dot(self.axis) > 0.0));
                if !any {
                    return Ok(None);
                }
            }
            self.lengthen();
        }
        let f = self.out.iter().map(|ix| ix.iter().map(|&k| self.pos[k]).collect()).collect();
        let s = self.out_src.iter().map(|s| s.and_then(|k| src_of.get(k).copied())).collect();
        Ok(Some((f, s)))
    }

    fn orient(&mut self) {
        let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (f, ix) in self.idx.iter().enumerate() {
            for j in 0..ix.len() {
                edges.entry(pair(ix[j], ix[(j + 1) % ix.len()])).or_default().push(f);
            }
        }
        let follows = |ix: &[usize], a: usize, b: usize| ix.iter().position(|&k| k == a).is_some_and(|j| ix[(j + 1) % ix.len()] == b);
        let mut done = vec![false; self.idx.len()];
        for f0 in 0..self.idx.len() {
            if done[f0] {
                continue;
            }
            let mut queue = std::collections::VecDeque::from([f0]);
            let mut piece = Vec::new();
            done[f0] = true;
            let (mut closed, mut bad) = (true, false);
            while let Some(f) = queue.pop_front() {
                piece.push(f);
                let m = self.idx[f].len();
                for j in 0..m {
                    let (a, b) = (self.idx[f][j], self.idx[f][(j + 1) % m]);
                    let fs = &edges[&pair(a, b)];
                    if fs.len() != 2 {
                        closed = false;
                        continue;
                    }
                    let g = if fs[0] == f { fs[1] } else { fs[0] };
                    if g == f {
                        continue;
                    }
                    if follows(&self.idx[g], a, b) {
                        if done[g] {
                            bad = true;
                        } else {
                            self.idx[g].reverse();
                        }
                    }
                    if !done[g] {
                        done[g] = true;
                        queue.push_back(g);
                    }
                }
            }
            if bad || !closed {
                continue;
            }
            let mut vol = 0.0;
            for &f in &piece {
                let ix = &self.idx[f];
                for j in 1..ix.len() - 1 {
                    vol += self.pos[ix[0]].dot(self.pos[ix[j]].cross(self.pos[ix[j + 1]]));
                }
            }
            if vol < 0.0 {
                for &f in &piece {
                    self.idx[f].reverse();
                }
            }
        }
    }

    fn add_out(&mut self, mut ix: Vec<usize>, stat: bool, orig: Option<&[usize]>) -> usize {
        let mut j = ix.len();
        while j > 1 {
            j -= 1;
            if ix[j] == ix[j - 1] {
                ix.remove(j);
            }
        }
        while ix.len() > 1 && ix.last() == ix.first() {
            ix.pop();
        }
        let edges: Vec<usize> = orig.map(|o| o.to_vec()).unwrap_or_else(|| ix.clone());
        self.out.push(ix);
        self.out_src.push(self.src);
        let n = self.out.len() - 1;
        if stat {
            if let Some(st) = &mut self.stat {
                for j in 0..edges.len() {
                    st.insert((edges[j], edges[(j + 1) % edges.len()]), n);
                }
            }
        }
        n
    }

    fn walk_edge(&mut self, i: usize, k: usize, out: &mut Vec<usize>) {
        let o = if self.after(i) { self.moved(i) } else { i };
        out.push(o);
        if !self.after(i) && self.after(k) {
            if self.s(self.pos[i]).abs() <= EPS {
                let m = self.moved(i);
                out.push(m);
            } else {
                let c = self.cut_pos(i, k);
                out.push(c);
                let m = self.moved(c);
                out.push(m);
            }
        } else if self.after(i) && !self.after(k) {
            if self.s(self.pos[k]).abs() <= EPS {
                let m = self.moved(k);
                out.push(m);
            } else {
                let c = self.cut_pos(i, k);
                let m = self.moved(c);
                out.push(m);
                out.push(c);
            }
        }
    }

    fn lengthen(&mut self) {
        self.out.clear();
        self.out_src.clear();
        self.stat = Some(HashMap::new());
        self.moving_edges.clear();
        for f in 0..self.idx.len() {
            self.src = Some(f);
            let ix = self.idx[f].clone();
            self.do_face(&ix, true);
        }
        // una arista sobre el plano de una cara que se mueve, cuyo vecino queda: el paralelogramo entre ellos
        for (p, q, moving) in self.moving_edges.clone() {
            let Some(&st) = self.stat.as_ref().unwrap().get(&(q, p)) else { continue };
            let (mq, mp) = (self.moved(q), self.moved(p));
            self.out.push(vec![mq, mp, p, q]);
            self.out_src.push(self.out_src[st]);
            let band = self.out.len() - 1;
            if self.normal(&self.out[moving]).is_some_and(|n| n.dot(self.axis).abs() < PARALLEL) {
                self.merge(moving, band, mp, mq);
            } else if self.normal(&self.out[st]).is_some_and(|n| n.dot(self.axis).abs() < PARALLEL) {
                self.merge(st, band, q, p);
            }
        }
        self.remove_empty();
        self.clean_collinear();
    }

    fn do_face(&mut self, ix: &[usize], split: bool) {
        let m = ix.len();
        let (mut npos, mut nneg, mut ncross) = (0, 0, 0);
        for j in 0..m {
            let s = self.s(self.pos[ix[j]]);
            if s > EPS {
                npos += 1;
            }
            if s < -EPS {
                nneg += 1;
            }
            if self.after(ix[j]) != self.after(ix[(j + 1) % m]) {
                ncross += 1;
            }
        }
        let moving = if npos == 0 && nneg == 0 { self.normal(ix).is_some_and(|n| n.dot(self.axis) > 0.0) } else { nneg == 0 };
        if npos == 0 && !moving {
            self.add_out(ix.to_vec(), true, None);
            return;
        }
        if moving {
            let out: Vec<usize> = ix.iter().map(|&i| self.moved(i)).collect();
            let o = self.add_out(out, false, None);
            for j in 0..m {
                let k = (j + 1) % m;
                if self.s(self.pos[ix[j]]).abs() <= EPS && self.s(self.pos[ix[k]]).abs() <= EPS {
                    self.moving_edges.push((ix[j], ix[k], o));
                }
            }
            return;
        }
        if self.normal(ix).is_some_and(|n| n.dot(self.axis).abs() < PARALLEL) {
            // el eje yace en su plano: una cara, con el paralelogramo en ella
            let mut out = Vec::new();
            for j in 0..m {
                self.walk_edge(ix[j], ix[(j + 1) % m], &mut out);
            }
            self.add_out(out, true, Some(ix));
        } else if ncross == 2 || !split {
            self.split_face(ix);
        } else {
            self.triangulated(ix);
        }
    }

    fn split_face(&mut self, ix: &[usize]) {
        let m = ix.len();
        let (mut b, mut a) = (Vec::new(), Vec::new());
        let (mut ca, mut cb) = (0, 0);
        for j in 0..m {
            let (i, k) = (ix[j], ix[(j + 1) % m]);
            if !self.after(i) {
                if !self.after(k) {
                    b.push(i);
                } else {
                    if self.s(self.pos[i]).abs() <= EPS {
                        ca = i;
                        b.push(i);
                    } else {
                        ca = self.cut_pos(i, k);
                        b.push(i);
                        b.push(ca);
                    }
                    let m2 = self.moved(ca);
                    a.push(m2);
                }
            } else {
                let mi = self.moved(i);
                a.push(mi);
                if !self.after(k) {
                    if self.s(self.pos[k]).abs() <= EPS {
                        cb = k;
                    } else {
                        cb = self.cut_pos(i, k);
                        b.push(cb);
                    }
                    let mb = self.moved(cb);
                    a.push(mb);
                }
            }
        }
        self.add_out(b, true, Some(ix));
        self.add_out(a, false, None);
        let (ma, mb) = (self.moved(ca), self.moved(cb));
        self.add_out(vec![cb, ca, ma, mb], false, None);
    }

    fn triangulated(&mut self, ix: &[usize]) {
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
            let mut tri = vec![ix[t[0]], ix[t[1]], ix[t[2]]];
            if self.normal(&tri).is_some_and(|m| m.dot(n) < 0.0) {
                tri.swap(1, 2);
            }
            self.do_face(&tri, false);
        }
    }

    fn shorten(&mut self) {
        self.out.clear();
        self.out_src.clear();
        for f in 0..self.idx.len() {
            let ix = self.idx[f].clone();
            let o: Vec<usize> = ix.iter().map(|&j| if self.moves(self.pos[j]) { self.moved(j) } else { j }).collect();
            self.out.push(o);
            self.out_src.push(Some(f));
        }
        self.remove_empty();
        // las caras otra vez en un plano, tocándose en el plano de corte, se unen
        loop {
            let mut merged = false;
            let mut edge: HashMap<(usize, usize), usize> = HashMap::new();
            'faces: for f in 0..self.out.len() {
                let m = self.out[f].len();
                for j in 0..m {
                    let (p, q) = (self.out[f][j], self.out[f][(j + 1) % m]);
                    if self.s(self.pos[p]).abs() > EPS || self.s(self.pos[q]).abs() > EPS {
                        continue;
                    }
                    if let Some(&o) = edge.get(&(q, p)) {
                        if o != f && self.normal(&self.out[f]).zip(self.normal(&self.out[o])).is_some_and(|(a, b)| a.dot(b) > 1.0 - 1e-9) {
                            self.merge(o, f, q, p);
                            self.out[f].clear();
                            self.remove_empty();
                            merged = true;
                            break 'faces;
                        }
                    }
                    edge.insert((p, q), f);
                }
            }
            if !merged {
                break;
            }
        }
        for f in 0..self.pos.len() {
            if self.s(self.pos[f]).abs() <= EPS {
                self.mark_new(f);
            }
        }
        self.clean_collinear();
    }

    /// Une la cara b a la cara a a lo largo de la arista u -> w de a (w -> u en b); b queda vacía
    fn merge(&mut self, ia: usize, ib: usize, u: usize, w: usize) {
        let (a, b) = (self.out[ia].clone(), self.out[ib].clone());
        let Some(ja) = (0..a.len()).find(|&j| a[j] == u && a[(j + 1) % a.len()] == w) else { return };
        let Some(jb) = (0..b.len()).find(|&j| b[j] == w && b[(j + 1) % b.len()] == u) else { return };
        let mut res: Vec<usize> = (1..=a.len()).map(|k| a[(ja + k) % a.len()]).collect();
        res.extend((2..b.len()).map(|k| b[(jb + k) % b.len()]));
        self.out[ia] = res;
        self.out[ib].clear();
    }

    fn remove_empty(&mut self) {
        let mut f = self.out.len();
        while f > 0 {
            f -= 1;
            let ix = &mut self.out[f];
            let mut j = ix.len();
            while j > 1 {
                j -= 1;
                if ix[j] == ix[j - 1] {
                    ix.remove(j);
                }
            }
            while ix.len() > 1 && ix.last() == ix.first() {
                ix.pop();
            }
            if ix.len() < 3 || self.normal(&self.out[f]).is_none() {
                self.out.remove(f);
                self.out_src.remove(f);
            }
        }
    }

    /// Quita los vértices nuevos que quedan en el medio de un lado recto en toda cara que los usa
    fn clean_collinear(&mut self) {
        loop {
            let mut any = false;
            let mut uses: Vec<(usize, Vec<usize>)> = Vec::new();
            for f in 0..self.out.len() {
                for &iv in &self.out[f] {
                    if !self.new.contains(&iv) {
                        continue;
                    }
                    match uses.iter_mut().find(|u| u.0 == iv) {
                        Some(u) => {
                            if !u.1.contains(&f) {
                                u.1.push(f);
                            }
                        }
                        None => uses.push((iv, vec![f])),
                    }
                }
            }
            for (iv, fs) in uses {
                let ok = fs.iter().all(|&f| {
                    let ix = &self.out[f];
                    let m = ix.len();
                    let Some(j) = ix.iter().position(|&k| k == iv) else { return false };
                    if ix[j + 1..].contains(&iv) {
                        return false;
                    }
                    m > 3 && self.collinear(ix[(j + m - 1) % m], iv, ix[(j + 1) % m])
                });
                if !ok {
                    continue;
                }
                for &f in &fs {
                    if let Some(j) = self.out[f].iter().position(|&k| k == iv) {
                        self.out[f].remove(j);
                    }
                }
                any = true;
            }
            if !any {
                break;
            }
        }
    }
}
