//! Booleanas entre sólidos cerrados (`MeshBool`): unión, resta e intersección de MESH con caras planas. El motor es un
//! árbol BSP por sólido (csg.js): cada cara, en polígonos convexos (los cóncavos triangulados), se recorta contra el árbol
//! del otro sólido y la parte que pertenece a la operación queda. Luego las piezas de cada cara original se vuelven a
//! juntar (`rebuild`): sus aristas interiores se anulan de a pares, lo que queda se encadena en contornos y cada
//! contorno es de nuevo una cara plana, con la textura y el acabado de la cara de donde vino. Una cara que queda con
//! huecos (una MESH no tiene) va en triángulos. Al final un vértice que cae en el medio de la arista de una cara vecina se
//! agrega a esa cara para que la malla siga cerrada.
//!
//! Diferencias con Gambas: las caras salen en el orden en que se encuentran los grupos aquí (Gambas recorre una tabla hash),
//! y las diagonales ocultas de una cara con huecos (`Face.wireframe`) no se conservan, pues el archivo no las guarda.

use std::collections::HashMap;

use glam::DVec3;

use crate::imprint::Look;

/// Una distancia a un plano que cuenta como estar sobre él (m).
const EPS: f64 = 1e-5;
const MAX_POLYS: usize = 20000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Union,
    Subtract,
    Intersect,
}

/// Un sólido: sus caras (polígonos) y el aspecto de cada cara (acabado, textura).
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub faces: Vec<Vec<DVec3>>,
    pub looks: Vec<Look>,
}

#[derive(Clone)]
struct Poly {
    v: Vec<DVec3>,
    n: DVec3,
    d: f64,
    src: usize,
}

impl Poly {
    fn flip(&mut self) {
        self.v.reverse();
        self.n = -self.n;
        self.d = -self.d;
    }
    fn blank(&self) -> Poly {
        Poly { v: Vec::new(), n: self.n, d: self.d, src: self.src }
    }
}

#[derive(Default)]
struct Node {
    plane: Option<(DVec3, f64)>,
    polys: Vec<Poly>,
    front: Option<usize>,
    back: Option<usize>,
}

/// Los árboles BSP, en una sola arena.
#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
}

/// Los vértices de un sólido por posición (a 1e-5 m).
#[derive(Default)]
struct Positions {
    pos: Vec<DVec3>,
    keys: HashMap<[i64; 3], usize>,
}

impl Positions {
    fn add(&mut self, p: DVec3) -> usize {
        let k = [(p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64];
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }
}

/// La normal unitaria de una cara, None sin área (Newell).
fn newell(pts: &[DVec3]) -> Option<DVec3> {
    let mut n = DVec3::ZERO;
    for i in 0..pts.len() {
        let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
        n += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
    }
    let l = n.length();
    (l >= 1e-12).then(|| n / l)
}

/// Una dirección unitaria perpendicular a `n`: con v = n x u, un contorno antihorario en (u, v) mira hacia `n`.
fn basis(n: DVec3) -> DVec3 {
    let a = if n.x.abs() <= n.y.abs() && n.x.abs() <= n.z.abs() {
        DVec3::X
    } else if n.y.abs() <= n.z.abs() {
        DVec3::Y
    } else {
        DVec3::Z
    };
    a.cross(n).normalize()
}

fn area2(uv: &[(f64, f64)], a: usize, b: usize, c: usize) -> f64 {
    (uv[b].0 - uv[a].0) * (uv[c].1 - uv[a].1) - (uv[c].0 - uv[a].0) * (uv[b].1 - uv[a].1)
}

fn is_convex(uv: &[(f64, f64)]) -> bool {
    let n = uv.len();
    (0..n).all(|i| area2(uv, i, (i + 1) % n, (i + 2) % n) >= -1e-12)
}

fn triangulate(uv: &[(f64, f64)], holes: &[usize]) -> Vec<usize> {
    let flat: Vec<f64> = uv.iter().flat_map(|p| [p.0, p.1]).collect();
    earcutr::earcut(&flat, holes, 2).unwrap_or_default()
}

/// Las caras de un sólido como polígonos convexos mirando hacia afuera, y los aspectos (`Polygons`). `own_texture`/`first_texture`:
/// una cara sin textura toma la de la entidad cuando es la del segundo sólido y difiere de la del primero.
fn polygons(s: &Solid, own_texture: &str, first_texture: Option<&str>, looks: &mut Vec<Look>) -> Result<Vec<Poly>, String> {
    if s.faces.len() < 4 {
        return Err("A boolean needs closed solids (MESH)".into());
    }
    let mut pos = Positions::default();
    let mut idx: Vec<Vec<usize>> = Vec::new();
    let mut mat: Vec<Look> = Vec::new();
    for (f, face) in s.faces.iter().enumerate() {
        let mut a1: Vec<usize> = Vec::new();
        for p in face {
            let k = pos.add(*p);
            if a1.last() == Some(&k) {
                continue;
            }
            a1.push(k);
        }
        while a1.len() > 1 && a1.last() == a1.first() {
            a1.pop();
        }
        if a1.len() < 3 {
            continue;
        }
        idx.push(a1);
        let mut look = s.looks.get(f).cloned().unwrap_or_default();
        if let Some(first) = first_texture {
            if look.1.is_empty() && !own_texture.is_empty() && own_texture != first {
                look.1 = own_texture.to_string();
            }
        }
        mat.push(look);
    }
    if !orient(&mut idx, &pos.pos) {
        return Err("A boolean needs closed solids: a mesh is open".into());
    }
    let mut out = Vec::new();
    for (i, a1) in idx.iter().enumerate() {
        let pts: Vec<DVec3> = a1.iter().map(|&k| pos.pos[k]).collect();
        let Some(n) = newell(&pts) else { continue };
        looks.push(mat[i].clone());
        let src = looks.len() - 1;
        let mk = |ids: &[usize]| {
            let v: Vec<DVec3> = ids.iter().map(|&k| pos.pos[k]).collect();
            let d = n.dot(v[0]);
            Poly { v, n, d, src }
        };
        if a1.len() == 3 {
            out.push(mk(a1));
            continue;
        }
        let u = basis(n);
        let w = n.cross(u);
        let uv: Vec<(f64, f64)> = pts.iter().map(|p| (p.dot(u), p.dot(w))).collect();
        if is_convex(&uv) {
            out.push(mk(a1));
        } else {
            let tri = triangulate(&uv, &[]);
            for t in tri.chunks_exact(3) {
                if area2(&uv, t[0], t[1], t[2]) > 0.0 {
                    out.push(mk(&[a1[t[0]], a1[t[1]], a1[t[2]]]));
                } else {
                    out.push(mk(&[a1[t[0]], a1[t[2]], a1[t[1]]]));
                }
            }
        }
    }
    Ok(out)
}

/// Caras con un solo sentido, mirando hacia afuera, pieza por pieza. Falso si una arista no la comparten dos caras.
fn orient(idx: &mut [Vec<usize>], pos: &[DVec3]) -> bool {
    let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (i, f) in idx.iter().enumerate() {
        for j in 0..f.len() {
            edges.entry(pair(f[j], f[(j + 1) % f.len()])).or_default().push(i);
        }
    }
    if edges.values().any(|f| f.len() != 2) {
        return false;
    }
    let mut done = vec![false; idx.len()];
    for i0 in 0..idx.len() {
        if done[i0] {
            continue;
        }
        let mut queue = vec![i0];
        let mut piece = Vec::new();
        done[i0] = true;
        while let Some(i) = queue.pop() {
            piece.push(i);
            let n = idx[i].len();
            for j in 0..n {
                let (a, b) = (idx[i][j], idx[i][(j + 1) % n]);
                let fs = &edges[&pair(a, b)];
                let g = if fs[0] == i { fs[1] } else { fs[0] };
                if g == i || done[g] {
                    continue;
                }
                let k = idx[g].iter().position(|&x| x == a).unwrap_or(0);
                if idx[g][(k + 1) % idx[g].len()] == b {
                    idx[g].reverse();
                }
                done[g] = true;
                queue.push(g);
            }
        }
        let mut vol = 0.0;
        for &i in &piece {
            let a1 = &idx[i];
            let p0 = pos[a1[0]];
            for j in 1..a1.len() - 1 {
                vol += p0.dot(pos[a1[j]].cross(pos[a1[j + 1]]));
            }
        }
        if vol < 0.0 {
            for &i in &piece {
                idx[i].reverse();
            }
        }
    }
    true
}

// ------------------------------------------------------------------------ el árbol

/// Divide `h` por el plano del nodo: en las listas de los que están sobre él (mirando al mismo lado o al otro), delante o
/// detrás, enteros o en dos piezas.
fn cleave(plane: (DVec3, f64), h: &Poly, co_front: &mut Vec<Poly>, co_back: &mut Vec<Poly>, front: &mut Vec<Poly>, back: &mut Vec<Poly>) {
    let (pn, pd) = plane;
    let n = h.v.len();
    let mut ty = vec![0u8; n];
    let mut dist = vec![0.0; n];
    let mut all = 0u8;
    for i in 0..n {
        let d = pn.dot(h.v[i]) - pd;
        dist[i] = d;
        if d < -EPS {
            ty[i] = 2;
        } else if d > EPS {
            ty[i] = 1;
        }
        all |= ty[i];
    }
    match all {
        0 => {
            if pn.dot(h.n) > 0.0 {
                co_front.push(h.clone());
            } else {
                co_back.push(h.clone());
            }
        }
        1 => front.push(h.clone()),
        2 => back.push(h.clone()),
        _ => {
            let (mut hf, mut hb) = (h.blank(), h.blank());
            for i in 0..n {
                let j = (i + 1) % n;
                if ty[i] != 2 {
                    hf.v.push(h.v[i]);
                }
                if ty[i] != 1 {
                    hb.v.push(h.v[i]);
                }
                if (ty[i] | ty[j]) == 3 {
                    let t = dist[i] / (dist[i] - dist[j]);
                    let p = h.v[i] + (h.v[j] - h.v[i]) * t;
                    hf.v.push(p);
                    hb.v.push(p);
                }
            }
            if hf.v.len() >= 3 {
                front.push(hf);
            }
            if hb.v.len() >= 3 {
                back.push(hb);
            }
        }
    }
}

impl Tree {
    fn new_node(&mut self) -> usize {
        self.nodes.push(Node::default());
        self.nodes.len() - 1
    }

    fn build(polys: Vec<Poly>) -> (Tree, usize) {
        let mut t = Tree::default();
        let root = t.new_node();
        t.add_to(root, polys);
        (t, root)
    }

    /// Agrega polígonos al árbol bajo `root`.
    fn add_to(&mut self, root: usize, polys: Vec<Poly>) {
        let mut stack = vec![(root, polys)];
        while let Some((node, list)) = stack.pop() {
            if list.is_empty() {
                continue;
            }
            if self.nodes[node].plane.is_none() {
                self.nodes[node].plane = Some((list[0].n, list[0].d));
            }
            let plane = self.nodes[node].plane.unwrap();
            let (mut front, mut back, mut co) = (Vec::new(), Vec::new(), Vec::new());
            let mut co2 = Vec::new();
            for h in &list {
                cleave(plane, h, &mut co, &mut co2, &mut front, &mut back);
            }
            self.nodes[node].polys.extend(co);
            self.nodes[node].polys.extend(co2);
            if !front.is_empty() {
                let f = match self.nodes[node].front {
                    Some(f) => f,
                    None => {
                        let f = self.new_node();
                        self.nodes[node].front = Some(f);
                        f
                    }
                };
                stack.push((f, front));
            }
            if !back.is_empty() {
                let b = match self.nodes[node].back {
                    Some(b) => b,
                    None => {
                        let b = self.new_node();
                        self.nodes[node].back = Some(b);
                        b
                    }
                };
                stack.push((b, back));
            }
        }
    }

    /// Lo que queda de `polys` fuera del sólido del árbol.
    fn clip_polys(&self, root: usize, polys: &[Poly]) -> Vec<Poly> {
        let Some(_) = self.nodes[root].plane else { return polys.to_vec() };
        let mut result = Vec::new();
        let mut stack = vec![(root, polys.to_vec())];
        while let Some((node, list)) = stack.pop() {
            let plane = self.nodes[node].plane.unwrap_or((DVec3::Y, 0.0));
            let (mut front, mut back) = (Vec::new(), Vec::new());
            for h in &list {
                let (mut cf, mut cb) = (Vec::new(), Vec::new());
                cleave(plane, h, &mut cf, &mut cb, &mut front, &mut back);
                front.extend(cf);
                back.extend(cb);
            }
            if !front.is_empty() {
                match self.nodes[node].front {
                    Some(f) => stack.push((f, front)),
                    None => result.extend(front),
                }
            }
            // nada detrás: lo que está detrás está adentro, y se va
            if !back.is_empty() {
                if let Some(b) = self.nodes[node].back {
                    stack.push((b, back));
                }
            }
        }
        result
    }

    /// Los nodos bajo `root`.
    fn under(&self, root: usize) -> Vec<usize> {
        let mut all = Vec::new();
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            all.push(n);
            if let Some(f) = self.nodes[n].front {
                stack.push(f);
            }
            if let Some(b) = self.nodes[n].back {
                stack.push(b);
            }
        }
        all
    }

    fn invert(&mut self, root: usize) {
        for n in self.under(root) {
            let node = &mut self.nodes[n];
            for p in &mut node.polys {
                p.flip();
            }
            if let Some((pn, pd)) = node.plane {
                node.plane = Some((-pn, -pd));
            }
            std::mem::swap(&mut node.front, &mut node.back);
        }
    }

    fn all_polys(&self, root: usize) -> Vec<Poly> {
        self.under(root).into_iter().flat_map(|n| self.nodes[n].polys.clone()).collect()
    }
}

/// Quita del árbol `a` (raíz `ra`) lo que está dentro del árbol `b` (raíz `rb`): `ClipTo`.
fn clip_to(a: &mut Tree, ra: usize, b: &Tree, rb: usize) {
    for n in a.under(ra) {
        let polys = std::mem::take(&mut a.nodes[n].polys);
        a.nodes[n].polys = b.clip_polys(rb, &polys);
    }
}

/// Los dos árboles viven en una arena cada uno; las operaciones que recortan uno con el otro necesitan ambos.
fn combine_polys(pa: Vec<Poly>, pb: Vec<Poly>, op: Op) -> Vec<Poly> {
    let (mut a, ra) = Tree::build(pa);
    let (mut b, rb) = Tree::build(pb);
    match op {
        Op::Union => {
            clip_to(&mut a, ra, &b, rb);
            clip_to(&mut b, rb, &a, ra);
            b.invert(rb);
            clip_to(&mut b, rb, &a, ra);
            b.invert(rb);
            let add = b.all_polys(rb);
            a.add_to(ra, add);
        }
        Op::Subtract => {
            a.invert(ra);
            clip_to(&mut a, ra, &b, rb);
            clip_to(&mut b, rb, &a, ra);
            b.invert(rb);
            clip_to(&mut b, rb, &a, ra);
            b.invert(rb);
            let add = b.all_polys(rb);
            a.add_to(ra, add);
            a.invert(ra);
        }
        Op::Intersect => {
            a.invert(ra);
            clip_to(&mut b, rb, &a, ra);
            b.invert(rb);
            clip_to(&mut a, ra, &b, rb);
            clip_to(&mut b, rb, &a, ra);
            let add = b.all_polys(rb);
            a.add_to(ra, add);
            a.invert(ra);
        }
    }
    a.all_polys(ra)
}

// ------------------------------------------------------------------------ de las piezas a las caras

/// Una cuenta de aristas que recuerda el orden en que llegaron sus claves.
#[derive(Default)]
struct Counts {
    map: HashMap<(usize, usize), i32>,
    order: Vec<(usize, usize)>,
}

impl Counts {
    fn bump(&mut self, k: (usize, usize)) {
        match self.map.get_mut(&k) {
            Some(n) => *n += 1,
            None => {
                self.map.insert(k, 1);
                self.order.push(k);
            }
        }
    }
    /// Una menos; verdadero si había una.
    fn drop_one(&mut self, k: (usize, usize)) -> bool {
        match self.map.get(&k).copied() {
            Some(n) if n > 1 => {
                self.map.insert(k, n - 1);
                true
            }
            Some(_) => {
                self.map.remove(&k);
                self.order.retain(|x| *x != k);
                true
            }
            None => false,
        }
    }
}

fn dedupe_loop(a1: &mut Vec<usize>) {
    while a1.len() > 1 && a1.last() == a1.first() {
        a1.pop();
    }
}

/// Los vértices de `others` que caen sobre el segmento a-b, en orden a lo largo de él (a menos de 2 EPS).
fn on_segment(pos: &[DVec3], a: usize, b: usize, others: &[usize]) -> Vec<usize> {
    let (p, q) = (pos[a], pos[b]);
    let len2 = (q - p).length_squared();
    if len2 < 1e-20 {
        return Vec::new();
    }
    let mut found: Vec<(f64, usize)> = Vec::new();
    for &k in others {
        if k == a || k == b {
            continue;
        }
        let r = pos[k];
        let t = (r - p).dot(q - p) / len2;
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        if (p + (q - p) * t - r).length_squared() > 4.0 * EPS * EPS {
            continue;
        }
        let at = found.iter().position(|x| x.0 > t).unwrap_or(found.len());
        found.insert(at, (t, k));
    }
    found.into_iter().map(|x| x.1).collect()
}

fn loop_area(uv: &[(f64, f64)]) -> f64 {
    let n = uv.len();
    (0..n).map(|i| uv[i].0 * uv[(i + 1) % n].1 - uv[(i + 1) % n].0 * uv[i].1).sum::<f64>() / 2.0
}

fn uv_of(pos: &[DVec3], l: &[usize], u: DVec3, v: DVec3) -> Vec<(f64, f64)> {
    l.iter().map(|&k| (pos[k].dot(u), pos[k].dot(v))).collect()
}

/// El contorno sin los vértices que quedaron en el medio de un lado recto.
fn straight(pos: &[DVec3], l: &[usize], u: DVec3, v: DVec3) -> Vec<usize> {
    let mut out = l.to_vec();
    loop {
        if out.len() <= 3 {
            return out;
        }
        let uv = uv_of(pos, &out, u, v);
        let n = out.len();
        let mut removed = None;
        for i in 0..n {
            let (a, c) = ((i + n - 1) % n, (i + 1) % n);
            let (ax, ay) = (uv[i].0 - uv[a].0, uv[i].1 - uv[a].1);
            let (bx, by) = (uv[c].0 - uv[i].0, uv[c].1 - uv[i].1);
            let cross = ax * by - ay * bx;
            let dot = ax * bx + ay * by;
            if dot > 0.0 && cross.abs() <= 1e-7 * ((ax * ax + ay * ay) * (bx * bx + by * by)).sqrt() + 1e-12 {
                removed = Some(i);
                break;
            }
        }
        match removed {
            Some(i) => {
                out.remove(i);
            }
            None => return out,
        }
    }
}

/// Si el punto (x, y) está dentro del contorno.
fn point_in_contour(c: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut inside = false;
    let n = c.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (c[i], c[j]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Las piezas de una cara original, otra vez una cara por contorno.
fn merge_group(group: &[Poly], looks: &[Look], pos: &mut Positions, faces: &mut Vec<Vec<usize>>, face_looks: &mut Vec<Look>) {
    let look = looks[group[0].src].clone();
    let nrm = group[0].n;
    let u = basis(nrm);
    let v = nrm.cross(u);
    let (mut from, mut to, mut group_v): (Vec<usize>, Vec<usize>, Vec<usize>) = (vec![], vec![], vec![]);
    for h in group {
        let mut a1: Vec<usize> = Vec::new();
        for p in &h.v {
            let k = pos.add(*p);
            if a1.last() == Some(&k) {
                continue;
            }
            a1.push(k);
        }
        dedupe_loop(&mut a1);
        if a1.len() < 3 {
            continue;
        }
        for i in 0..a1.len() {
            from.push(a1[i]);
            to.push(a1[(i + 1) % a1.len()]);
            if !group_v.contains(&a1[i]) {
                group_v.push(a1[i]);
            }
        }
    }
    // cada arista dividida por los vértices del grupo sobre ella; las que van y vuelven se anulan
    let mut left = Counts::default();
    for i in 0..from.len() {
        let (a, b) = (from[i], to[i]);
        let mut chain = vec![a];
        chain.extend(on_segment(&pos.pos, a, b, &group_v));
        chain.push(b);
        for j in 0..chain.len() - 1 {
            if !left.drop_one((chain[j + 1], chain[j])) {
                left.bump((chain[j], chain[j + 1]));
            }
        }
    }
    // lo que queda es el borde: desde cada vértice, adónde va
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut out_order: Vec<usize> = Vec::new();
    let mut border: std::collections::HashSet<(usize, usize)> = Default::default();
    for k in &left.order {
        let n = left.map[k];
        for _ in 0..n {
            if !out.contains_key(&k.0) {
                out_order.push(k.0);
            }
            out.entry(k.0).or_default().push(k.1);
        }
        border.insert(*k);
    }
    // encadenado en contornos: en un vértice con varias salidas, la que gira más a la izquierda
    let mut loops: Vec<Vec<usize>> = Vec::new();
    let mut areas: Vec<f64> = Vec::new();
    for &start in &out_order {
        while out.get(&start).is_some_and(|l| !l.is_empty()) {
            let mut lp = vec![start];
            let mut prev = start;
            let mut cur = out.get_mut(&start).unwrap().pop().unwrap();
            let mut guard = 0;
            while cur != start {
                lp.push(cur);
                let Some(a1) = out.get_mut(&cur) else { break };
                if a1.is_empty() {
                    break;
                }
                let mut best = 0;
                if a1.len() > 1 {
                    let (p, q) = (pos.pos[prev], pos.pos[cur]);
                    let (ux, uy) = (q.dot(u) - p.dot(u), q.dot(v) - p.dot(v));
                    let mut fbest = -10.0;
                    for (j, &rr) in a1.iter().enumerate() {
                        let r = pos.pos[rr];
                        let (vx, vy) = (r.dot(u) - q.dot(u), r.dot(v) - q.dot(v));
                        let ang = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
                        if ang > fbest {
                            fbest = ang;
                            best = j;
                        }
                    }
                }
                prev = cur;
                cur = a1.remove(best);
                guard += 1;
                if guard > 100000 {
                    break;
                }
            }
            if cur != start {
                continue; // it didn't close: lost (it shouldn't happen)
            }
            let lp = straight(&pos.pos, &lp, u, v);
            if lp.len() < 3 {
                continue;
            }
            let t = loop_area(&uv_of(&pos.pos, &lp, u, v));
            if t.abs() < 1e-12 {
                continue;
            }
            loops.push(lp);
            areas.push(t);
        }
    }
    // los contornos antihorarios son caras; los horarios, huecos del que los contiene
    for i in 0..loops.len() {
        if areas[i] <= 0.0 {
            continue;
        }
        let mut uv = uv_of(&pos.pos, &loops[i], u, v);
        let outer_n = loops[i].len();
        let mut all = loops[i].clone();
        let mut hole_start: Vec<usize> = Vec::new();
        for j in 0..loops.len() {
            if areas[j] >= 0.0 {
                continue;
            }
            let hole = uv_of(&pos.pos, &loops[j], u, v);
            if !point_in_contour(&uv[..outer_n], hole[0].0, hole[0].1) {
                continue;
            }
            if areas[j].abs() >= areas[i] {
                continue;
            }
            hole_start.push(all.len());
            all.extend(&loops[j]);
            uv.extend(hole);
            areas[j] = 0.0; // it has its owner
        }
        if hole_start.is_empty() {
            faces.push(all);
            face_looks.push(look.clone());
            continue;
        }
        let tri = triangulate(&uv, &hole_start);
        for t in tri.chunks_exact(3) {
            let (a, mut b, mut c) = (t[0], t[1], t[2]);
            if area2(&uv, a, b, c) < 0.0 {
                std::mem::swap(&mut b, &mut c);
            }
            if area2(&uv, a, b, c).abs() < 1e-14 {
                continue;
            }
            faces.push(vec![all[a], all[b], all[c]]);
            face_looks.push(look.clone());
        }
    }
}

/// Una arista sin pareja (la cara vecina la tiene dividida): se agregan los vértices que caen sobre ella.
fn mend(faces: &mut [Vec<usize>], pos: &[DVec3]) {
    for _ in 0..3 {
        let mut dir: std::collections::HashSet<(usize, usize)> = Default::default();
        for f in faces.iter() {
            for j in 0..f.len() {
                dir.insert((f[j], f[(j + 1) % f.len()]));
            }
        }
        let mut lone: Vec<usize> = Vec::new();
        for f in faces.iter() {
            for j in 0..f.len() {
                let (a, b) = (f[j], f[(j + 1) % f.len()]);
                if dir.contains(&(b, a)) {
                    continue;
                }
                for k in [a, b] {
                    if !lone.contains(&k) {
                        lone.push(k);
                    }
                }
            }
        }
        if lone.is_empty() {
            return;
        }
        let mut changed = false;
        for f in faces.iter_mut() {
            let n = f.len();
            let mut new = Vec::with_capacity(n);
            for j in 0..n {
                let (a, b) = (f[j], f[(j + 1) % n]);
                new.push(a);
                if dir.contains(&(b, a)) {
                    continue;
                }
                for k in on_segment(pos, a, b, &lone) {
                    new.push(k);
                    changed = true;
                }
            }
            *f = new;
        }
        if !changed {
            return;
        }
    }
}

fn rebuild(pieces: Vec<Poly>, looks: &[Look]) -> Result<Solid, String> {
    let mut pos = Positions::default();
    // las piezas por la cara de donde vinieron, en el orden en que se vieron primero
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<Poly>> = HashMap::new();
    for h in pieces {
        if !groups.contains_key(&h.src) {
            order.push(h.src);
        }
        groups.entry(h.src).or_default().push(h);
    }
    let (mut faces, mut face_looks) = (Vec::new(), Vec::new());
    for src in order {
        merge_group(&groups[&src], looks, &mut pos, &mut faces, &mut face_looks);
    }
    if faces.is_empty() {
        return Err("Nothing would be left".into());
    }
    mend(&mut faces, &pos.pos);
    Ok(Solid { faces: faces.iter().map(|f| f.iter().map(|&k| pos.pos[k]).collect()).collect(), looks: face_looks })
}

/// `Combine`: `a` unido con `b`, restado o intersecado por ella. `a_texture`, `b_texture` son las texturas propias de las
/// entidades: las superficies cortadas de `b` toman la suya cuando sus caras no tienen.
pub fn combine(a: &Solid, a_texture: &str, b: &Solid, b_texture: &str, op: Op) -> Result<Solid, String> {
    let mut looks: Vec<Look> = Vec::new();
    let pa = polygons(a, a_texture, None, &mut looks)?;
    let pb = polygons(b, b_texture, Some(a_texture), &mut looks)?;
    if pa.len() + pb.len() > MAX_POLYS {
        return Err("The solids have too many faces for a boolean".into());
    }
    let out = combine_polys(pa, pb, op);
    if out.is_empty() {
        return Err("Nothing would be left".into());
    }
    rebuild(out, &looks)
}

/// El volumen de un sólido cerrado (positivo mirando hacia afuera), para las pruebas y verificaciones.
pub fn volume(s: &Solid) -> f64 {
    let mut v = 0.0;
    for f in &s.faces {
        for j in 1..f.len().saturating_sub(1) {
            v += f[0].dot(f[j].cross(f[j + 1])) / 6.0;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una caja de caras mirando hacia afuera.
    pub fn cuboid(lo: DVec3, hi: DVec3) -> Solid {
        let p = |x: bool, y: bool, z: bool| DVec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z });
        let faces = vec![
            vec![p(false, false, false), p(false, true, false), p(true, true, false), p(true, false, false)],
            vec![p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)],
            vec![p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)],
            vec![p(false, true, false), p(false, true, true), p(true, true, true), p(true, true, false)],
            vec![p(false, false, false), p(false, false, true), p(false, true, true), p(false, true, false)],
            vec![p(true, false, false), p(true, true, false), p(true, true, true), p(true, false, true)],
        ];
        let n = faces.len();
        Solid { faces, looks: vec![Default::default(); n] }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn two_boxes_union_subtract_intersect() {
        let a = cuboid(DVec3::ZERO, DVec3::new(2.0, 2.0, 2.0));
        let b = cuboid(DVec3::new(1.0, 1.0, 1.0), DVec3::new(3.0, 3.0, 3.0));
        let u = combine(&a, "", &b, "", Op::Union).unwrap();
        assert!(near(volume(&u), 8.0 + 8.0 - 1.0), "{}", volume(&u));
        let s = combine(&a, "", &b, "", Op::Subtract).unwrap();
        assert!(near(volume(&s), 8.0 - 1.0), "{}", volume(&s));
        let i = combine(&a, "", &b, "", Op::Intersect).unwrap();
        assert!(near(volume(&i), 1.0), "{}", volume(&i));
        // todo resultado es cerrado: cada arista está en dos caras
        for r in [&u, &s, &i] {
            let mut edges: HashMap<(i64, i64, i64, i64, i64, i64), i32> = HashMap::new();
            let k = |p: DVec3| ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
            for f in &r.faces {
                for j in 0..f.len() {
                    let (a, b) = (k(f[j]), k(f[(j + 1) % f.len()]));
                    *edges.entry((a.0, a.1, a.2, b.0, b.1, b.2)).or_default() += 1;
                }
            }
            for (&(a0, a1, a2, b0, b1, b2), _) in &edges {
                assert!(edges.contains_key(&(b0, b1, b2, a0, a1, a2)), "an edge without its partner");
            }
        }
    }

    #[test]
    fn a_hole_through_a_wall_and_what_is_left() {
        // un muro de 4 x 3 x 0,2 menos una caja que lo atraviesa: aparecen las caras de la abertura, y la cara de frente tiene un hueco
        let wall = cuboid(DVec3::ZERO, DVec3::new(4.0, 3.0, 0.2));
        let tool = cuboid(DVec3::new(1.0, 0.5, -1.0), DVec3::new(2.0, 2.0, 1.0));
        let r = combine(&wall, "", &tool, "Frame", Op::Subtract).unwrap();
        assert!(near(volume(&r), 4.0 * 3.0 * 0.2 - 1.0 * 1.5 * 0.2), "{}", volume(&r));
        // los cuatro lados de la abertura toman la textura de la herramienta
        assert_eq!(r.looks.iter().filter(|l| l.1 == "Frame").count(), 4);
    }

    #[test]
    fn nothing_left_and_open_meshes_are_refused() {
        let a = cuboid(DVec3::ZERO, DVec3::ONE);
        let far = cuboid(DVec3::splat(5.0), DVec3::splat(6.0));
        assert_eq!(combine(&a, "", &far, "", Op::Intersect).unwrap_err(), "Nothing would be left");
        let mut open = a.clone();
        open.faces.pop();
        assert_eq!(combine(&open, "", &a, "", Op::Union).unwrap_err(), "A boolean needs closed solids: a mesh is open");
        let few = Solid { faces: vec![vec![DVec3::ZERO, DVec3::X, DVec3::Y]], looks: vec![Default::default()] };
        assert_eq!(combine(&few, "", &a, "", Op::Union).unwrap_err(), "A boolean needs closed solids (MESH)");
    }
}
