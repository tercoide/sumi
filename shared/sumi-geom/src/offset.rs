//! Equidistancia en 3D (`MeshOffset`, Cmd OFFSET). Una MESH: sus caras se orientan (hacia afuera cuando es cerrada), el
//! plano de cada cara se mueve d a lo largo de su normal y cada vértice va donde se encuentran los planos movidos de sus
//! caras (exacto hasta tres planos distintos, así las caras quedan planas; más, como el polo de una esfera, por mínimos
//! cuadrados). d > 0 crece, d < 0 encoge; si una cara o una arista se da vuelta se rechaza. Como cáscara se conservan ambas
//! superficies, la interior vuelta hacia el hueco, y una malla abierta recibe una tira en su borde que las une. Una POLYLINE
//! o LINE plana se desplaza en su plano, con las esquinas en inglete; d > 0 es hacia afuera en una cerrada y a la izquierda
//! (vista desde la normal del plano) en una abierta, o hacia un punto.

use glam::DVec3;
use std::collections::HashMap;

use crate::imprint::Look;

const EPS: f64 = 1e-9;

fn newell_of(ix: &[usize], pos: &[DVec3]) -> Option<DVec3> {
    let mut n = DVec3::ZERO;
    for j in 0..ix.len() {
        let (p, q) = (pos[ix[j]], pos[ix[(j + 1) % ix.len()]]);
        n += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
    }
    (n.length() >= 1e-12).then(|| n.normalize())
}

/// Gauss con pivoteo parcial; None si es singular
fn solve(m0: &[f64], n: usize, b0: &[f64]) -> Option<Vec<f64>> {
    let (mut m, mut b) = (m0.to_vec(), b0.to_vec());
    for i in 0..n {
        let mut p = i;
        for j in i + 1..n {
            if m[j * n + i].abs() > m[p * n + i].abs() {
                p = j;
            }
        }
        if m[p * n + i].abs() < 1e-10 {
            return None;
        }
        if p != i {
            for k in 0..n {
                m.swap(i * n + k, p * n + k);
            }
            b.swap(i, p);
        }
        for j in i + 1..n {
            let f = m[j * n + i] / m[i * n + i];
            for k in i..n {
                m[j * n + k] -= f * m[i * n + k];
            }
            b[j] -= f * b[i];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut f = b[i];
        for k in i + 1..n {
            f -= m[i * n + k] * x[k];
        }
        x[i] = f / m[i * n + i];
    }
    Some(x)
}

/// Cuánto se mueve un vértice: d desde cada plano distinto de sus caras
fn displacement(faces: &[usize], normals: &[DVec3], d: f64) -> Option<DVec3> {
    let mut u: Vec<DVec3> = Vec::new();
    for &f in faces {
        let n = normals[f];
        if !u.iter().any(|x| x.dot(n) > 0.99999) {
            u.push(n);
        }
    }
    if u.len() <= 3 {
        // la solución de menor norma: suma y_k u_k con (U U^T) y = d
        let g: Vec<f64> = u.iter().flat_map(|a| u.iter().map(move |b| a.dot(*b))).collect();
        let y = solve(&g, u.len(), &vec![d; u.len()])?;
        return Some(u.iter().zip(&y).fold(DVec3::ZERO, |a, (n, k)| a + *n * *k));
    }
    let mut a = [0.0; 9];
    let mut bv = [0.0; 3];
    for n in &u {
        let v = [n.x, n.y, n.z];
        for i in 0..3 {
            for j in 0..3 {
                a[i * 3 + j] += v[i] * v[j];
            }
            bv[i] += v[i] * d;
        }
    }
    let y = solve(&a, 3, &bv)?;
    Some(DVec3::new(y[0], y[1], y[2]))
}

struct M {
    pos: Vec<DVec3>,
    keys: HashMap<(i64, i64, i64), usize>,
    idx: Vec<Vec<usize>>,
    looks: Vec<Look>,
}

impl M {
    fn add_pos(&mut self, p: DVec3) -> usize {
        let k = ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }

    /// Cada pieza orientada; una abierta se juzga desde el centro de su borde, como si se cerrara con un abanico plano desde allí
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
            if bad {
                continue;
            }
            let mut c = DVec3::ZERO;
            if !closed {
                let mut n = 0;
                for &f in &piece {
                    let ix = &self.idx[f];
                    for j in 0..ix.len() {
                        if edges[&pair(ix[j], ix[(j + 1) % ix.len()])].len() == 1 {
                            c += self.pos[ix[j]];
                            n += 1;
                        }
                    }
                }
                if n == 0 {
                    continue;
                }
                c /= n as f64;
            }
            let mut vol = 0.0;
            for &f in &piece {
                let ix = &self.idx[f];
                for j in 1..ix.len() - 1 {
                    vol += (self.pos[ix[0]] - c).dot((self.pos[ix[j]] - c).cross(self.pos[ix[j + 1]] - c));
                }
            }
            if vol.abs() < 1e-12 {
                continue;
            }
            if vol < 0.0 {
                for &f in &piece {
                    self.idx[f].reverse();
                }
            }
        }
    }
}

/// Una MESH desplazada (o hecha cáscara): sus caras nuevas y aspectos; la tira de una cáscara toma `strip_look`
pub fn offset_mesh(faces: &[Vec<DVec3>], looks: &[Look], d: f64, shell: bool, strip_look: &Look) -> Result<(Vec<Vec<DVec3>>, Vec<Look>), String> {
    if d == 0.0 {
        return Err("The distance must not be zero".into());
    }
    if faces.is_empty() {
        return Err("The mesh has no faces".into());
    }
    let mut m = M { pos: Vec::new(), keys: HashMap::new(), idx: Vec::new(), looks: Vec::new() };
    for (i, f) in faces.iter().enumerate() {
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
        if ix.len() < 3 {
            continue;
        }
        m.idx.push(ix);
        m.looks.push(looks.get(i).cloned().unwrap_or_default());
    }
    m.orient();
    let mut normals = Vec::new();
    for ix in &m.idx {
        normals.push(newell_of(ix, &m.pos).ok_or("A face has no area")?);
    }
    let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); m.pos.len()];
    for (f, ix) in m.idx.iter().enumerate() {
        for &i in ix {
            if !faces_of[i].contains(&f) {
                faces_of[i].push(f);
            }
        }
    }
    let mut new = Vec::new();
    for i in 0..m.pos.len() {
        if faces_of[i].is_empty() {
            new.push(m.pos[i]);
            continue;
        }
        let dv = displacement(&faces_of[i], &normals, d).ok_or("The faces at a vertex can't be offset together")?;
        new.push(m.pos[i] + dv);
    }
    let turn = "The offset is too large for this shape: a face would turn over";
    for (f, ix) in m.idx.iter().enumerate() {
        for j in 0..ix.len() {
            let (a, b) = (ix[j], ix[(j + 1) % ix.len()]);
            if (m.pos[b] - m.pos[a]).dot(new[b] - new[a]) <= EPS {
                return Err(turn.into());
            }
        }
        match newell_of(ix, &new) {
            Some(n) if n.dot(normals[f]) > 0.0 => {}
            _ => return Err(turn.into()),
        }
    }
    let to_pts = |ix: &[usize], pos: &[DVec3]| ix.iter().map(|&k| pos[k]).collect::<Vec<_>>();
    if !shell {
        return Ok((m.idx.iter().map(|ix| to_pts(ix, &new)).collect(), m.looks.clone()));
    }
    // una cáscara: ambas superficies (la interior vuelta) y una tira en cada arista abierta
    let n_old = m.pos.len();
    let mut all = m.pos.clone();
    all.extend(&new);
    let (mut out, mut out_looks) = (Vec::new(), Vec::new());
    for (f, ix) in m.idx.iter().enumerate() {
        let rev: Vec<usize> = ix.iter().map(|&i| i + n_old).collect();
        let mut a = ix.clone();
        let mut b = rev;
        if d < 0.0 {
            b.reverse();
        } else {
            a.reverse();
        }
        out.push(a);
        out.push(b);
        out_looks.push(m.looks[f].clone());
        out_looks.push(m.looks[f].clone());
    }
    let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let mut count: HashMap<(usize, usize), usize> = HashMap::new();
    for ix in &m.idx {
        for j in 0..ix.len() {
            *count.entry(pair(ix[j], ix[(j + 1) % ix.len()])).or_default() += 1;
        }
    }
    for ix in &m.idx {
        for j in 0..ix.len() {
            let (a, b) = (ix[j], ix[(j + 1) % ix.len()]);
            if count[&pair(a, b)] != 1 {
                continue;
            }
            out.push(if d < 0.0 { vec![b, a, a + n_old, b + n_old] } else { vec![a, b, b + n_old, a + n_old] });
            out_looks.push(strip_look.clone());
        }
    }
    Ok((out.iter().map(|ix| to_pts(ix, &all)).collect(), out_looks))
}

fn on_plane(p: &[DVec3], n: DVec3) -> bool {
    p.iter().all(|q| (*q - p[0]).dot(n).abs() <= 1e-6)
}

/// El plano de una curva (`CurvePlane`): su extrusión si sus puntos yacen en él (no el de una LINE), si no el de sus puntos
/// (Newell), si no el plano de dibujo o uno principal que la contenga (una recta)
pub fn curve_plane(p: &[DVec3], extrusion: Option<DVec3>, drawing: DVec3) -> Option<DVec3> {
    let mut n = extrusion.and_then(|e| e.try_normalize()).filter(|n| on_plane(p, *n));
    if n.is_none() && p.len() >= 3 {
        let mut s = DVec3::ZERO;
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            s += DVec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
        }
        if s.length() >= 1e-12 {
            let m = s.normalize();
            if !on_plane(p, m) {
                return None;
            }
            n = Some(m);
        }
    }
    if n.is_none() {
        n = drawing.try_normalize().filter(|d| on_plane(p, *d)).or_else(|| [DVec3::Y, DVec3::Z, DVec3::X].into_iter().find(|d| on_plane(p, *d)));
    }
    n
}

/// Una curva plana desplazada en su plano (esquinas en inglete): los puntos nuevos
pub fn offset_curve(p: &[DVec3], closed: bool, plane: DVec3, d: f64, side: Option<DVec3>) -> Result<Vec<DVec3>, String> {
    if d == 0.0 {
        return Err("The distance must not be zero".into());
    }
    if p.len() < 2 {
        return Err("The curve has no segments".into());
    }
    let closed = closed && p.len() > 2;
    let nseg = if closed { p.len() } else { p.len() - 1 };
    let mut w = Vec::new();
    for i in 0..nseg {
        let u = (p[(i + 1) % p.len()] - p[i]).try_normalize().ok_or("The curve has a segment without length")?;
        w.push(plane.cross(u).try_normalize().ok_or("The curve is not flat")?);
    }
    let seg_dist = |q: DVec3, a: DVec3, b: DVec3| {
        let ab = b - a;
        let l2 = ab.length_squared();
        if l2 < 1e-24 {
            return (q - a).length();
        }
        let t = ((q - a).dot(ab) / l2).clamp(0.0, 1.0);
        (q - (a + ab * t)).length()
    };
    let left = if let Some(s) = side {
        let best = (0..nseg).min_by(|a, b| seg_dist(s, p[*a], p[(*a + 1) % p.len()]).total_cmp(&seg_dist(s, p[*b], p[(*b + 1) % p.len()]))).unwrap_or(0);
        d.abs() * if (s - p[best]).dot(w[best]) >= 0.0 { 1.0 } else { -1.0 }
    } else if closed {
        let area: f64 = (0..p.len()).map(|i| (p[i] - p[0]).cross(p[(i + 1) % p.len()] - p[0]).dot(plane)).sum::<f64>() / 2.0;
        // antihorario: la izquierda es el interior
        if area > 0.0 { -d } else { d }
    } else {
        d
    };
    let mut out = Vec::new();
    for j in 0..p.len() {
        if !closed && (j == 0 || j == p.len() - 1) {
            let wj = w[if j == 0 { 0 } else { nseg - 1 }];
            out.push(p[j] + wj * left);
            continue;
        }
        let (w0, w1) = (w[if j == 0 { nseg - 1 } else { j - 1 }], w[j % nseg]);
        let c = 1.0 + w0.dot(w1);
        if c < 1e-6 {
            return Err("The curve turns back on itself".into());
        }
        out.push(p[j] + (w0 + w1) * (left / c));
    }
    for i in 0..nseg {
        if (p[(i + 1) % p.len()] - p[i]).dot(out[(i + 1) % out.len()] - out[i]) <= EPS {
            return Err("The offset is too large for this curve: a segment would turn over".into());
        }
    }
    Ok(out)
}
