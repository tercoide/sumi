//! Sopas de triángulos hechas sólidos propiamente dichos (`TriMesh.Clean`): vértices soldados por posición (0,01 mm), triángulos
//! sin área descartados, uniones en T divididas (un vértice en el medio de la arista de borde de otro triángulo, que las
//! caras MESH tienen donde una cara recibió un punto que su vecina no), los triángulos de cada pieza conexa vueltos del
//! mismo lado, y cada pieza cerrada hacia afuera. Lo usa la exportación STL.

use std::collections::HashMap;

use glam::DVec3;

/// Vértices más cerca que esto (m) son uno.
pub const WELD: f64 = 0.00001;
const MAX_TJUNCTION_WORK: f64 = 4.0e8;

/// La sopa limpia.
#[derive(Debug, Default)]
pub struct Cleaned {
    pub tris: Vec<[DVec3; 3]>,
    /// Cada arista tiene exactamente dos triángulos.
    pub closed: bool,
    pub open_edges: usize,
    /// Para cada triángulo de salida, su triángulo en la entrada.
    pub source: Vec<usize>,
}

struct Soup {
    pos: Vec<DVec3>,
    tri: Vec<usize>,
    src: Vec<usize>,
}

fn edge_key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

impl Soup {
    fn load(input: &[[DVec3; 3]]) -> Soup {
        let mut keys: HashMap<[i64; 3], usize> = HashMap::new();
        let mut s = Soup { pos: Vec::new(), tri: Vec::new(), src: Vec::new() };
        for (t, tri) in input.iter().enumerate() {
            let mut idx = [0usize; 3];
            for i in 0..3 {
                let p = tri[i];
                let k = [(p.x / WELD).round() as i64, (p.y / WELD).round() as i64, (p.z / WELD).round() as i64];
                idx[i] = *keys.entry(k).or_insert_with(|| {
                    s.pos.push(p);
                    s.pos.len() - 1
                });
            }
            if idx[0] == idx[1] || idx[1] == idx[2] || idx[0] == idx[2] {
                continue;
            }
            let n = (s.pos[idx[1]] - s.pos[idx[0]]).cross(s.pos[idx[2]] - s.pos[idx[0]]);
            if n.length_squared() < (WELD * WELD).powi(2) {
                continue;
            }
            s.tri.extend(idx);
            s.src.push(t);
        }
        s
    }

    fn edges(&self) -> HashMap<(usize, usize), Vec<usize>> {
        let mut e: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for t in 0..self.tri.len() / 3 {
            for i in 0..3 {
                e.entry(edge_key(self.tri[t * 3 + i], self.tri[t * 3 + (i + 1) % 3])).or_default().push(t * 3 + i);
            }
        }
        e
    }

    fn split_t_junctions(&mut self) -> bool {
        let edges = self.edges();
        let mut border: Vec<usize> = Vec::new();
        let mut verts: Vec<usize> = Vec::new();
        let mut seen: std::collections::HashSet<usize> = Default::default();
        let mut keys: Vec<_> = edges.iter().filter(|(_, c)| c.len() == 1).map(|(k, c)| (*k, c[0])).collect();
        keys.sort_unstable_by_key(|x| x.1);
        for (_, corner) in keys {
            border.push(corner);
            let t = corner / 3;
            let i = corner % 3;
            for v in [self.tri[t * 3 + i], self.tri[t * 3 + (i + 1) % 3]] {
                if seen.insert(v) {
                    verts.push(v);
                }
            }
        }
        if border.is_empty() || border.len() as f64 * verts.len() as f64 > MAX_TJUNCTION_WORK {
            return false;
        }
        let mut split: HashMap<usize, Vec<usize>> = HashMap::new(); // triangle -> [corner, points in order...]
        for &corner in &border {
            let t = corner / 3;
            let i = corner % 3;
            let (a, b) = (self.tri[t * 3 + i], self.tri[t * 3 + (i + 1) % 3]);
            let u = self.pos[b] - self.pos[a];
            let l2 = u.length_squared();
            if l2 <= 0.0 || split.contains_key(&t) {
                continue;
            }
            let mut inside: Vec<(f64, usize)> = Vec::new();
            for &m in &verts {
                if m == a || m == b {
                    continue;
                }
                let w = self.pos[m] - self.pos[a];
                let s = w.dot(u) / l2;
                if s <= 0.0 || s >= 1.0 {
                    continue;
                }
                if (w - u * s).length_squared() > WELD * WELD * 4.0 {
                    continue;
                }
                inside.push((s, m));
            }
            if inside.is_empty() {
                continue;
            }
            inside.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut list = vec![i];
            list.extend(inside.into_iter().map(|x| x.1));
            split.insert(t, list);
        }
        if split.is_empty() {
            return false;
        }
        let (mut tri, mut src) = (Vec::new(), Vec::new());
        for t in 0..self.tri.len() / 3 {
            let Some(list) = split.get(&t) else {
                tri.extend_from_slice(&self.tri[t * 3..t * 3 + 3]);
                src.push(self.src[t]);
                continue;
            };
            let i = list[0];
            let (a, b, c) = (self.tri[t * 3 + i], self.tri[t * 3 + (i + 1) % 3], self.tri[t * 3 + (i + 2) % 3]);
            // un abanico desde c: a, m1, ..., mk, b (el sentido del triángulo)
            let mut k = a;
            for &m in &list[1..] {
                tri.extend([k, m, c]);
                src.push(self.src[t]);
                k = m;
            }
            tri.extend([k, b, c]);
            src.push(self.src[t]);
        }
        self.tri = tri;
        self.src = src;
        true
    }

    fn flip(&mut self, t: usize) {
        self.tri.swap(t * 3 + 1, t * 3 + 2);
    }

    fn signed_volume(&self, t: usize) -> f64 {
        let (a, b, c) = (self.pos[self.tri[t * 3]], self.pos[self.tri[t * 3 + 1]], self.pos[self.tri[t * 3 + 2]]);
        a.dot(b.cross(c)) / 6.0
    }

    /// Vuelve cada pieza conexa igual que su primer triángulo, y cada pieza cerrada hacia afuera.
    fn orient(&mut self) -> (bool, usize) {
        let edges = self.edges();
        let open = edges.values().filter(|c| c.len() != 2).count();
        let n = self.tri.len() / 3;
        let mut piece = vec![0usize; n];
        let mut next = 0;
        for t0 in 0..n {
            if piece[t0] != 0 {
                continue;
            }
            next += 1;
            piece[t0] = next;
            let mut queue = vec![t0];
            let mut head = 0;
            let mut closed = true;
            while head < queue.len() {
                let t = queue[head];
                head += 1;
                for i in 0..3 {
                    let (a, b) = (self.tri[t * 3 + i], self.tri[t * 3 + (i + 1) % 3]);
                    let e = &edges[&edge_key(a, b)];
                    if e.len() != 2 {
                        closed = false;
                        continue;
                    }
                    let mut u = e[0] / 3;
                    if u == t {
                        u = e[1] / 3;
                    }
                    if piece[u] != 0 {
                        continue;
                    }
                    // el vecino tiene que recorrer la arista al revés: b -> a
                    for j in 0..3 {
                        if self.tri[u * 3 + j] == a && self.tri[u * 3 + (j + 1) % 3] == b {
                            self.flip(u);
                            break;
                        }
                    }
                    piece[u] = next;
                    queue.push(u);
                }
            }
            if !closed {
                continue;
            }
            let vol: f64 = queue.iter().map(|&t| self.signed_volume(t)).sum();
            if vol < 0.0 {
                for &t in &queue {
                    self.flip(t);
                }
            }
        }
        (open == 0, open)
    }
}

/// `Clean`.
pub fn clean(input: &[[DVec3; 3]]) -> Cleaned {
    let mut s = Soup::load(input);
    for _ in 0..3 {
        if !s.split_t_junctions() {
            break;
        }
    }
    let (closed, open_edges) = s.orient();
    let tris = s.tri.chunks_exact(3).map(|t| [s.pos[t[0]], s.pos[t[1]], s.pos[t[2]]]).collect();
    Cleaned { tris, closed, open_edges, source: s.src }
}

/// El volumen encerrado por una sopa cuyos triángulos miran hacia afuera (negativo si hacia adentro).
pub fn volume(tris: &[[DVec3; 3]]) -> f64 {
    tris.iter().map(|t| t[0].dot(t[1].cross(t[2])) / 6.0).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> Vec<[DVec3; 3]> {
        vec![[a, b, c], [a, c, d]]
    }

    /// Un cubo unitario cuyas caras tienen giros mezclados, y cuya cara superior está dividida para que un vecino tenga una unión en T.
    #[test]
    fn a_cube_of_loose_faces_becomes_a_closed_outward_solid() {
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        let mut soup = Vec::new();
        soup.extend(quad(p(0., 0., 0.), p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.)));
        // la superior es hacia adentro y en dos mitades: pone un vértice en el medio de las aristas de los lados
        soup.extend(quad(p(0., 0., 1.), p(0.5, 0., 1.), p(0.5, 1., 1.), p(0., 1., 1.)));
        soup.extend(quad(p(0.5, 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0.5, 1., 1.)));
        soup.extend(quad(p(0., 0., 0.), p(1., 0., 0.), p(1., 0., 1.), p(0., 0., 1.)));
        soup.extend(quad(p(0., 1., 0.), p(0., 1., 1.), p(1., 1., 1.), p(1., 1., 0.)));
        soup.extend(quad(p(0., 0., 0.), p(0., 0., 1.), p(0., 1., 1.), p(0., 1., 0.)));
        soup.extend(quad(p(1., 0., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.)));
        let c = clean(&soup);
        assert!(c.closed, "{} open edges", c.open_edges);
        assert!((volume(&c.tris) - 1.0).abs() < 1e-9, "{}", volume(&c.tris));
    }

    #[test]
    fn a_sheet_is_open() {
        let c = clean(&quad(DVec3::ZERO, DVec3::X, DVec3::new(1., 1., 0.), DVec3::Y));
        assert!(!c.closed);
        assert_eq!(c.open_edges, 4);
    }
}
