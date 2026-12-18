//! Curvas estampadas en las caras de una MESH, y empujar/tirar (`MeshImprint`).
//!
//! Una curva cerrada dentro de una cara deja la cara adentro y el anillo alrededor, dividido en dos por dos puentes desde
//! vértices de la cara, así las caras vecinas no ganan puntos en sus aristas y la malla sigue cerrada. Una curva abierta de
//! arista a arista divide la cara en dos; sus extremos se agregan a la cara vecina de cada arista que tocan, así no hay
//! uniones en T. Cortar quita una pieza: el interior (cerrada), o un lado de la línea; pasante, la misma curva se estampa
//! en la cara paralela del otro lado, ambos interiores se van y el hueco recibe sus paredes.
//! Empujar/tirar mueve una cara a lo largo de su normal hacia afuera: si toda cara que toca sus vértices es perpendicular
//! a ella (la cara superior de una caja) se estiran, si no sale con paredes nuevas (o entra como un nicho).
//!
//! Las caras conservan su aspecto (acabado y textura, por índice); las caras nuevas toman el aspecto de la cara de donde vinieron.

use glam::{DVec2, DVec3};
use serde_json::{json, Value};
use std::collections::HashMap;
use sumi_file::Entity;

/// Un punto más cerca que esto de una cara está sobre ella, m
const TOL: f64 = 1e-4;

/// El aspecto de una cara: los nombres de su acabado y textura ("" = ninguno)
pub type Look = (String, String);

pub struct Mesh {
    pos: Vec<DVec3>,
    keys: HashMap<(i64, i64, i64), usize>,
    pub idx: Vec<Vec<usize>>,
    looks: Vec<Look>,
    dead: Vec<bool>,
    last_curve: Vec<usize>,
}

fn key(p: DVec3) -> (i64, i64, i64) {
    ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64)
}

/// Los ejes locales de una normal (`puntos.EjesLocales`): x = Y x n (o +X cuando n es vertical), y = n x x
pub fn axes(n: DVec3) -> (DVec3, DVec3) {
    let n = n.normalize();
    let x = DVec3::new(n.z, 0.0, -n.x);
    let x = if x.length() < 1e-9 { DVec3::X } else { x.normalize() };
    (x, n.cross(x))
}

/// Si un punto está dentro de un contorno 2D (`Earcut.PointInContour`, par-impar)
pub fn point_in(c: &[DVec2], p: DVec2) -> bool {
    let mut inside = false;
    let mut j = c.len() - 1;
    for i in 0..c.len() {
        if (c[i].y > p.y) != (c[j].y > p.y) && p.x < (c[j].x - c[i].x) * (p.y - c[i].y) / (c[j].y - c[i].y) + c[i].x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn area2(c: &[DVec2]) -> f64 {
    let mut a = 0.0;
    for i in 0..c.len() {
        let (p, q) = (c[i], c[(i + 1) % c.len()]);
        a += (q.x - p.x) * (q.y + p.y);
    }
    a
}

fn newell(p: &[DVec3]) -> DVec3 {
    let mut n = DVec3::ZERO;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        n += DVec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    n
}

fn border_distance(f: &[DVec2], p: DVec2) -> f64 {
    let mut best = f64::MAX;
    for i in 0..f.len() {
        let (a, b) = (f[i], f[(i + 1) % f.len()]);
        let l2 = (b - a).length_squared();
        if l2 < 1e-24 {
            continue;
        }
        let t = ((p - a).dot(b - a) / l2).clamp(0.0, 1.0);
        best = best.min((p - a - (b - a) * t).length());
    }
    best
}

/// Si los segmentos ab y cd se cruzan (tocarse en un extremo no cuenta)
fn cross2(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let d1 = (d.x - c.x) * (a.y - c.y) - (d.y - c.y) * (a.x - c.x);
    let d2 = (d.x - c.x) * (b.y - c.y) - (d.y - c.y) * (b.x - c.x);
    let d3 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let d4 = (b.x - a.x) * (d.y - a.y) - (b.y - a.y) * (d.x - a.x);
    ((d1 > 1e-15 && d2 < -1e-15) || (d1 < -1e-15 && d2 > 1e-15)) && ((d3 > 1e-15 && d4 < -1e-15) || (d3 < -1e-15 && d4 > 1e-15))
}

fn ang180(mut a: f64) -> f64 {
    let pi = std::f64::consts::PI;
    while a > pi {
        a -= 2.0 * pi;
    }
    while a < -pi {
        a += 2.0 * pi;
    }
    a
}

/// Si una curva yace sobre una cara (sus puntos): en su plano y adentro (cerrada), o de arista a arista (abierta)
pub fn curve_on_face(face: &[DVec3], curve: &[DVec3], closed: bool) -> bool {
    if face.len() < 3 || curve.len() < 2 {
        return false;
    }
    let Some(n) = newell(face).try_normalize() else { return false };
    if curve.iter().any(|p| (*p - face[0]).dot(n).abs() > TOL) {
        return false;
    }
    let (ax, ay) = axes(n);
    let f2: Vec<DVec2> = face.iter().map(|p| DVec2::new(p.dot(ax), p.dot(ay))).collect();
    for (i, p) in curve.iter().enumerate() {
        let q = DVec2::new(p.dot(ax), p.dot(ay));
        if !closed && (i == 0 || i == curve.len() - 1) {
            if border_distance(&f2, q) > TOL {
                return false;
            }
        } else if !point_in(&f2, q) || border_distance(&f2, q) <= TOL {
            return false;
        }
    }
    true
}

/// La cara más cercana a un punto (`Measure.FaceNear`): la menor distancia a su plano; entre caras igual de cercanas (una cara
/// dividida), gana una cuyo plano es el mismo que el mejor si el punto cae adentro, si no el centro más cercano
pub fn face_near(faces: &[Vec<DVec3>], p: DVec3) -> Option<usize> {
    let (mut best, mut dbest, mut dcbest, mut in_best, mut nbest) = (None, f64::MAX, f64::MAX, false, DVec3::ZERO);
    for (i, f) in faces.iter().enumerate() {
        if f.is_empty() {
            continue;
        }
        let nn = newell(f);
        if nn.length() < 1e-9 {
            continue;
        }
        let n = nn.normalize();
        let s = n.dot(p - f[0]);
        let d = s.abs();
        let pc = f.iter().fold(DVec3::ZERO, |a, q| a + *q) / f.len() as f64;
        let dc = (p - pc).length();
        let mut inside = false;
        if d <= dbest + 1e-6 {
            // un rayo desde 1 m afuera a lo largo de la normal, de vuelta por el plano
            let (ax, ay) = axes(n);
            let f2: Vec<DVec2> = f.iter().map(|q| DVec2::new(q.dot(ax), q.dot(ay))).collect();
            inside = s + 1.0 >= 0.0 && point_in(&f2, DVec2::new(p.dot(ax), p.dot(ay)));
        }
        let mut better = d < dbest - 1e-6;
        if !better && (d - dbest).abs() <= 1e-6 {
            better = dc < dcbest;
            if n.dot(nbest).abs() > 0.9999 {
                better = (inside && !in_best) || (inside == in_best && dc < dcbest);
            }
        }
        if better {
            best = Some(i);
            dbest = d;
            dcbest = dc;
            in_best = inside;
            nbest = n;
        }
    }
    best
}

/// El área de un polígono 3D plano (la mitad del largo de su normal de Newell)
pub fn polygon_area(p: &[DVec3]) -> f64 {
    if p.len() < 3 { 0.0 } else { newell(p).length() / 2.0 }
}

/// El ángulo entre dos planos por sus normales, de 0 a 90 grados (`PlanesAngle`: el sentido de giro de una cara no es confiable)
pub fn planes_angle(a: DVec3, b: DVec3) -> Option<f64> {
    let (a, b) = (a.try_normalize()?, b.try_normalize()?);
    Some(a.dot(b).abs().clamp(0.0, 1.0).acos().to_degrees())
}

/// La normal de una cara (Newell), si tiene un plano
pub fn face_normal(f: &[DVec3]) -> Option<DVec3> {
    let n = newell(f);
    (n.length() >= 1e-9).then(|| n.normalize())
}

impl Mesh {
    /// La malla de estas caras (`Begin`): vértices soldados a 0,01 mm
    pub fn new(faces: &[Vec<DVec3>], looks: &[Look]) -> Mesh {
        let mut m = Mesh { pos: Vec::new(), keys: HashMap::new(), idx: Vec::new(), looks: Vec::new(), dead: Vec::new(), last_curve: Vec::new() };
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
            // una cara degenerada queda (para no correr los índices de las caras)
            m.dead.push(ix.len() < 3);
            m.idx.push(ix);
            m.looks.push(looks.get(i).cloned().unwrap_or_default());
        }
        m
    }

    fn add_pos(&mut self, p: DVec3) -> usize {
        let k = key(p);
        if let Some(&i) = self.keys.get(&k) {
            return i;
        }
        self.pos.push(p);
        self.keys.insert(k, self.pos.len() - 1);
        self.pos.len() - 1
    }

    fn rebuild_keys(&mut self) {
        self.keys = self.pos.iter().enumerate().map(|(i, p)| (key(*p), i)).collect();
    }

    fn pts(&self, f: usize) -> Vec<DVec3> {
        self.idx[f].iter().map(|&k| self.pos[k]).collect()
    }

    fn normal(&self, ix: &[usize]) -> Option<DVec3> {
        let p: Vec<DVec3> = ix.iter().map(|&k| self.pos[k]).collect();
        let n = newell(&p);
        (n.length() >= 1e-12).then(|| n.normalize())
    }

    fn centroid(&self, ix: &[usize]) -> DVec3 {
        ix.iter().fold(DVec3::ZERO, |a, &k| a + self.pos[k]) / ix.len() as f64
    }

    fn to2d(&self, ix: &[usize], ax: DVec3, ay: DVec3) -> Vec<DVec2> {
        ix.iter().map(|&k| DVec2::new(self.pos[k].dot(ax), self.pos[k].dot(ay))).collect()
    }

    fn inside_face(&self, ix: &[usize], p: DVec3, n: DVec3) -> bool {
        let (ax, ay) = axes(n);
        point_in(&self.to2d(ix, ax, ay), DVec2::new(p.dot(ax), p.dot(ay)))
    }

    fn push_face(&mut self, ix: Vec<usize>, look: Look) {
        self.idx.push(ix);
        self.looks.push(look);
        self.dead.push(false);
    }

    /// Las caras que quedan, orientadas (hacia afuera cuando es cerrada), con sus aspectos (`Save`)
    pub fn faces(&mut self) -> (Vec<Vec<DVec3>>, Vec<Look>) {
        self.orient();
        let mut f = Vec::new();
        let mut l = Vec::new();
        for i in 0..self.idx.len() {
            if !self.dead[i] {
                f.push(self.pts(i));
                l.push(self.looks[i].clone());
            }
        }
        (f, l)
    }

    pub fn remove(&mut self, f: usize) {
        if f < self.dead.len() {
            self.dead[f] = true;
        }
    }

    /// Estampa una curva en una cara: cerrada [interior, anillo 1, anillo 2], abierta [lado 1, lado 2] (lado 1 a la izquierda
    /// de la curva vista desde la normal de la cara)
    pub fn imprint(&mut self, f: usize, curve: &[DVec3], closed: bool) -> Result<Vec<usize>, String> {
        if f >= self.idx.len() || self.dead[f] {
            return Err("No such face".into());
        }
        if closed { self.imprint_closed(f, curve) } else { self.imprint_open(f, curve) }
    }

    fn imprint_closed(&mut self, f: usize, curve: &[DVec3]) -> Result<Vec<usize>, String> {
        let outer = self.idx[f].clone();
        let n = self.normal(&outer).ok_or("The face has no area")?;
        if !curve_on_face(&self.pts(f), curve, true) {
            return Err("The closed curve must lie inside the face".into());
        }
        let mut cidx: Vec<usize> = Vec::new();
        for p in curve {
            let j = self.add_pos(*p);
            if cidx.last() != Some(&j) {
                cidx.push(j);
            }
        }
        if cidx.len() > 1 && cidx.last() == cidx.first() {
            cidx.pop();
        }
        if cidx.len() < 3 {
            return Err("The curve is too small".into());
        }
        self.last_curve = cidx.clone();
        let (ax, ay) = axes(n);
        let o2 = self.to2d(&outer, ax, ay);
        let mut inner = cidx;
        let mut i2 = self.to2d(&inner, ax, ay);
        // el interior gira como la cara
        if area2(&i2).signum() != area2(&o2).signum() {
            inner.reverse();
            i2 = self.to2d(&inner, ax, ay);
        }
        let (no, ni) = (outer.len(), inner.len());
        let visible = |io: usize, j: usize, other: Option<(usize, usize)>| -> bool {
            let (a, b) = (o2[io], i2[j]);
            for k in 0..no {
                if k == io || (k + 1) % no == io {
                    continue;
                }
                if cross2(a, b, o2[k], o2[(k + 1) % no]) {
                    return false;
                }
            }
            for k in 0..ni {
                if k == j || (k + 1) % ni == j {
                    continue;
                }
                if cross2(a, b, i2[k], i2[(k + 1) % ni]) {
                    return false;
                }
            }
            if point_in(&i2, (a + b) / 2.0) {
                return false;
            }
            if let Some((io2, j2)) = other {
                if cross2(a, b, o2[io2], i2[j2]) {
                    return false;
                }
            }
            true
        };
        // el primer puente: el par visible más corto
        let mut best = f64::MAX;
        let (mut i1, mut k1) = (usize::MAX, 0);
        for io in 0..no {
            for j in 0..ni {
                let d = (o2[io] - i2[j]).length_squared();
                if d >= best || !visible(io, j, None) {
                    continue;
                }
                best = d;
                i1 = io;
                k1 = j;
            }
        }
        if i1 == usize::MAX {
            return Err("The curve can't be joined to the face".into());
        }
        // el segundo: desde el vértice de la cara más opuesto, por ángulo alrededor del centro de la curva
        let c = i2.iter().fold(DVec2::ZERO, |a, p| a + *p) / ni as f64;
        let ang1 = (o2[i1].y - c.y).atan2(o2[i1].x - c.x);
        let mut order: Vec<(f64, usize)> = (0..no).filter(|&io| io != i1).map(|io| (-ang180((o2[io].y - c.y).atan2(o2[io].x - c.x) - ang1).abs(), io)).collect();
        // un ordenamiento por inserción estable, como el SortBy de Gambas
        for i in 1..order.len() {
            let mut j = i;
            while j > 0 && order[j - 1].0 > order[j].0 {
                order.swap(j - 1, j);
                j -= 1;
            }
        }
        let (mut i2b, mut k2) = (usize::MAX, 0);
        for &(_, io) in &order {
            let mut best = f64::MAX;
            for j in 0..ni {
                if j == k1 {
                    continue;
                }
                let d = (o2[io] - i2[j]).length_squared();
                if d >= best || !visible(io, j, Some((i1, k1))) {
                    continue;
                }
                best = d;
                i2b = io;
                k2 = j;
            }
            if i2b != usize::MAX {
                break;
            }
        }
        if i2b == usize::MAX {
            return Err("The curve can't be joined to the face".into());
        }
        let ring = |from: usize, to: usize, kf: usize, kt: usize| -> Vec<usize> {
            let mut a = Vec::new();
            let mut j = from;
            while j != to {
                a.push(outer[j]);
                j = (j + 1) % no;
            }
            a.push(outer[to]);
            let mut j = kf;
            while j != kt {
                a.push(inner[j]);
                j = (j + ni - 1) % ni;
            }
            a.push(inner[kt]);
            a
        };
        let ra = ring(i1, i2b, k2, k1);
        let rb = ring(i2b, i1, k1, k2);
        let look = self.looks[f].clone();
        self.idx[f] = inner;
        self.push_face(ra, look.clone());
        self.push_face(rb, look);
        let l = self.idx.len();
        Ok(vec![f, l - 2, l - 1])
    }

    fn imprint_open(&mut self, f: usize, curve: &[DVec3]) -> Result<Vec<usize>, String> {
        if curve.len() < 2 {
            return Err("The curve needs two points".into());
        }
        let across = "The line must go across the face, from edge to edge";
        if !curve_on_face(&self.pts(f), curve, false) {
            return Err(across.into());
        }
        let s = self.on_border(f, curve[0]).ok_or(across)?;
        let t = self.on_border(f, curve[curve.len() - 1]).ok_or(across)?;
        if s == t {
            return Err(across.into());
        }
        let mut cv = vec![s];
        for p in &curve[1..curve.len() - 1] {
            let j = self.add_pos(*p);
            if cv.last() != Some(&j) {
                cv.push(j);
            }
        }
        cv.push(t);
        let face = self.idx[f].clone();
        let n = face.len();
        let js = face.iter().position(|&k| k == s).unwrap();
        let jt = face.iter().position(|&k| k == t).unwrap();
        if cv.len() == 2 && ((js + 1) % n == jt || (jt + 1) % n == js) {
            return Err("The line runs along an edge of the face".into());
        }
        self.last_curve = cv.clone();
        let mut a = Vec::new();
        let mut j = js;
        while j != jt {
            a.push(face[j]);
            j = (j + 1) % n;
        }
        a.extend(cv[1..].iter().rev());
        let mut b = Vec::new();
        let mut j = jt;
        while j != js {
            b.push(face[j]);
            j = (j + 1) % n;
        }
        b.extend(&cv[..cv.len() - 1]);
        if a.len() < 3 || b.len() < 3 {
            return Err("The line does not split the face".into());
        }
        let look = self.looks[f].clone();
        self.idx[f] = a;
        self.push_face(b, look);
        Ok(vec![f, self.idx.len() - 1])
    }

    /// El vértice de la cara donde está p: uno allí, o uno nuevo en la arista en que cae (agregado también a las otras
    /// caras que comparten esa arista)
    fn on_border(&mut self, f: usize, p: DVec3) -> Option<usize> {
        let face = self.idx[f].clone();
        if let Some(&k) = face.iter().find(|&&k| (self.pos[k] - p).length() < TOL) {
            return Some(k);
        }
        for j in 0..face.len() {
            let (a, b) = (face[j], face[(j + 1) % face.len()]);
            let (pa, pb) = (self.pos[a], self.pos[b]);
            let ab = pb - pa;
            let l2 = ab.length_squared();
            if l2 < 1e-18 {
                continue;
            }
            let t = (p - pa).dot(ab) / l2;
            if t <= 0.0 || t >= 1.0 || (p - (pa + ab * t)).length() > TOL {
                continue;
            }
            let k = self.add_pos(pa + ab * t);
            for g in 0..self.idx.len() {
                if self.dead[g] {
                    continue;
                }
                let m = self.idx[g].len();
                if let Some(jg) = (0..m).find(|&jg| {
                    let (x, y) = (self.idx[g][jg], self.idx[g][(jg + 1) % m]);
                    (x == a && y == b) || (x == b && y == a)
                }) {
                    self.idx[g].insert(jg + 1, k);
                }
            }
            return Some(k);
        }
        None
    }

    /// El hueco pasante: `inner` es el interior de una curva cerrada recién estampada en `f`
    pub fn through(&mut self, f: usize, inner: usize) -> Result<(), String> {
        let cf = self.last_curve.clone();
        self.orient();
        let n = self.normal(&self.idx[inner]).ok_or("The face has no area")?;
        let c = self.centroid(&self.idx[inner]);
        let (mut tbest, mut ibest) = (f64::MAX, usize::MAX);
        for g in 0..self.idx.len() {
            if self.dead[g] || g == inner {
                continue;
            }
            let Some(ng) = self.normal(&self.idx[g]) else { continue };
            if ng.dot(n).abs() < 0.9999 {
                continue;
            }
            let t = (self.pos[self.idx[g][0]] - c).dot(ng) / (-n.dot(ng));
            if t <= TOL || t >= tbest {
                continue;
            }
            if !self.inside_face(&self.idx[g], c - n * t, ng) {
                continue;
            }
            tbest = t;
            ibest = g;
        }
        if ibest == usize::MAX {
            return Err("There is no parallel face on the other side to go through".into());
        }
        let ng = self.normal(&self.idx[ibest]).unwrap();
        let o = self.pos[self.idx[ibest][0]];
        let proj: Vec<DVec3> = cf.iter().map(|&k| {
            let p = self.pos[k];
            let t = (p - o).dot(ng) / n.dot(ng);
            p - n * t
        }).collect();
        if !curve_on_face(&self.pts(ibest), &proj, true) {
            return Err("The hole does not fit in the face on the other side".into());
        }
        let new = self.imprint_closed(ibest, &proj)?;
        let cg = self.last_curve.clone();
        self.dead[inner] = true;
        self.dead[new[0]] = true;
        let look = self.looks[f].clone();
        for k in 0..cf.len() {
            let b = (k + 1) % cf.len();
            self.push_face(vec![cf[k], cf[b], cg[b], cg[k]], look.clone());
        }
        Ok(())
    }

    /// Cuál de los lados de una estampa abierta contiene p
    pub fn side_of(&self, sides: &[usize], p: DVec3) -> Option<usize> {
        sides.iter().copied().find(|&i| self.normal(&self.idx[i]).is_some_and(|n| self.inside_face(&self.idx[i], p, n)))
    }

    /// Empuja o tira de una cara d metros a lo largo de su normal hacia afuera
    pub fn push_pull(&mut self, f: usize, d: f64) -> Result<(), String> {
        if d == 0.0 {
            return Err("The distance must not be zero".into());
        }
        if f >= self.idx.len() || self.dead[f] {
            return Err("No such face".into());
        }
        self.orient();
        let face = self.idx[f].clone();
        let n = self.normal(&face).ok_or("The face has no area")?;
        let verts: std::collections::HashSet<usize> = face.iter().copied().collect();
        let mut stretch = true;
        let mut fmin = f64::MIN;
        for g in 0..self.idx.len() {
            if self.dead[g] || g == f || !self.idx[g].iter().any(|k| verts.contains(k)) {
                continue;
            }
            match self.normal(&self.idx[g]) {
                Some(ng) if ng.dot(n).abs() <= 1e-6 => {}
                _ => stretch = false,
            }
            for &j in &self.idx[g] {
                if verts.contains(&j) {
                    continue;
                }
                let s = (self.pos[j] - self.pos[face[0]]).dot(n);
                if s < 0.0 {
                    fmin = fmin.max(s);
                }
            }
        }
        let c = self.centroid(&face);
        if stretch && d < 0.0 && d <= fmin + 1e-9 {
            return Err("The face would go past the other side".into());
        }
        if d < 0.0 {
            let mut tbest = f64::MAX;
            for g in 0..self.idx.len() {
                if self.dead[g] || g == f {
                    continue;
                }
                let Some(ng) = self.normal(&self.idx[g]) else { continue };
                if ng.dot(n).abs() < 1e-9 {
                    continue;
                }
                let t = (self.pos[self.idx[g][0]] - c).dot(ng) / (-n.dot(ng));
                if t <= 1e-9 || t >= tbest {
                    continue;
                }
                if self.inside_face(&self.idx[g], c - n * t, ng) {
                    tbest = t;
                }
            }
            if -d >= tbest - 1e-9 {
                return Err("The pocket would reach the other side (to make a hole, use BREAK through)".into());
            }
        }
        if stretch {
            for &k in &face {
                self.pos[k] += n * d;
            }
            self.rebuild_keys();
            return Ok(());
        }
        let new: Vec<usize> = face.iter().map(|&k| { let p = self.pos[k] + n * d; self.add_pos(p) }).collect();
        let look = self.looks[f].clone();
        for j in 0..face.len() {
            let b = (j + 1) % face.len();
            self.push_face(vec![face[j], face[b], new[b], new[j]], look.clone());
        }
        self.idx[f] = new;
        Ok(())
    }

    /// Cada pieza orientada: cada tramo de aristas opuesto por sus dos caras; hacia afuera cuando es cerrada (`Orient`)
    fn orient(&mut self) {
        let pair = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for f in 0..self.idx.len() {
            if self.dead[f] {
                continue;
            }
            let m = self.idx[f].len();
            for j in 0..m {
                edges.entry(pair(self.idx[f][j], self.idx[f][(j + 1) % m])).or_default().push(f);
            }
        }
        let follows = |ix: &[usize], a: usize, b: usize| ix.iter().position(|&k| k == a).is_some_and(|j| ix[(j + 1) % ix.len()] == b);
        let mut done = vec![false; self.idx.len()];
        for f0 in 0..self.idx.len() {
            if done[f0] || self.dead[f0] {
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
}

/// La MESH que contiene una curva en una de sus caras, y esa cara
pub fn find_face<'a>(meshes: impl Iterator<Item = (usize, &'a [Vec<DVec3>])>, curve: &[DVec3], closed: bool) -> Option<(usize, usize)> {
    for (i, faces) in meshes {
        for (f, face) in faces.iter().enumerate() {
            if curve_on_face(face, curve, closed) {
                return Some((i, f));
            }
        }
    }
    None
}

/// Las caras de una MESH y el aspecto de cada cara (acabado, textura)
pub fn mesh_of(e: &Entity) -> (Vec<Vec<DVec3>>, Vec<Look>) {
    let faces: Vec<Vec<DVec3>> = e.extra.get("faces").and_then(Value::as_array).map(|a| a.iter().map(|f| f.as_array().map(|q| q.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default().chunks_exact(3).map(|c| DVec3::new(c[0], c[1], c[2])).collect()).collect()).unwrap_or_default();
    let name = |k: &str, i: usize| e.extra.get(k).and_then(|a| a.get(i)).and_then(Value::as_str).unwrap_or("").to_string();
    let looks = (0..faces.len()).map(|i| (name("face_finishes", i), name("face_textures", i))).collect();
    (faces, looks)
}

/// La entidad con las caras y aspectos de la malla
pub fn mesh_with(e: &Entity, m: &mut Mesh) -> Entity {
    let (faces, looks) = m.faces();
    let mut x = e.clone();
    x.extra.insert("faces".into(), json!(faces.iter().map(|f| f.iter().flat_map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>()).collect::<Vec<_>>()));
    for (k, pick) in [("face_finishes", 0), ("face_textures", 1)] {
        let names: Vec<String> = looks.iter().map(|l| if pick == 0 { l.0.clone() } else { l.1.clone() }).collect();
        if names.iter().any(|s| !s.is_empty()) {
            x.extra.insert(k.into(), json!(names));
        } else {
            x.extra.remove(k);
        }
    }
    x
}

/// Los puntos de una curva (una LINE, o una POLYLINE, o lo que pasa a serlo) y si es cerrada (`CurvePoints`)
pub fn curve_points(e: &Entity) -> Option<(Vec<DVec3>, bool)> {
    if e.entity == "LINE" {
        let p: Vec<DVec3> = e.points().take(2).map(DVec3::from).collect();
        return (p.len() == 2).then_some((p, false));
    }
    let (mut a, mut closed) = crate::sweep::profile_points(e).ok()?;
    if e.entity == "SPLINE" {
        return None;
    }
    closed = closed && a.len() > 2;
    if a.len() > 3 && (a[0] - a[a.len() - 1]).length() < 1e-4 {
        a.pop();
        closed = true;
    }
    Some((a, closed))
}
