//! Triángulos y líneas de un elemento, y las formas de que están hechos los elementos.

use glam::{DVec2, DVec3};

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
    /// Su textura (`Ctx::texture_ids`), 0 = ninguna: dibujada en su color.
    pub tex: u32,
    /// Dónde está en su textura, para una textura puesta por las UV del archivo (la propia de un Asset de malla); si no, sin uso.
    pub uv: [f32; 2],
}

/// La geometría de un elemento: triángulos (tres vértices cada uno) y segmentos (dos cada uno), en metros del mundo, Y arriba.
#[derive(Debug, Clone, Default)]
pub struct Geo {
    pub tris: Vec<Vertex>,
    pub lines: Vec<Vertex>,
    /// La textura que reciben los triángulos que se agregan ahora.
    pub tex: u32,
    /// Dónde empiezan los triángulos dibujados sólo por apariencia (los marcos y vidrios de un muro: Gambas no los tiene, así
    /// que las medidas y cantidades se detienen allí); None = todos son del elemento
    pub own_tris: Option<usize>,
}

impl Geo {
    /// Los triángulos propios del elemento (lo que se mide)
    pub fn own(&self) -> &[Vertex] {
        &self.tris[..self.own_tris.unwrap_or(self.tris.len()).min(self.tris.len())]
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty() && self.lines.is_empty()
    }

    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut it = self.tris.iter().chain(&self.lines).map(|v| v.pos);
        let first = it.next()?;
        let mut lo = to_d(first);
        let mut hi = lo;
        for p in it {
            let p = to_d(p);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        Some((lo, hi))
    }

    pub fn tri(&mut self, a: DVec3, b: DVec3, c: DVec3, color: [f32; 4]) {
        let n = (b - a).cross(c - a);
        let n = if n.length_squared() > 0.0 {
            n.normalize()
        } else {
            DVec3::Y
        };
        for p in [a, b, c] {
            self.tris.push(Vertex {
                pos: to_f(p),
                normal: to_f(n),
                color,
                tex: self.tex,
                uv: [0.0; 2],
            });
        }
    }

    pub fn quad(&mut self, a: DVec3, b: DVec3, c: DVec3, d: DVec3, color: [f32; 4]) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    pub fn line(&mut self, a: DVec3, b: DVec3, color: [f32; 4]) {
        for p in [a, b] {
            self.lines.push(Vertex {
                pos: to_f(p),
                normal: [0.0; 3],
                color,
                tex: 0,
                uv: [0.0; 2],
            });
        }
    }

    pub fn polyline(&mut self, pts: &[DVec3], closed: bool, color: [f32; 4]) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], color);
        }
        if closed && pts.len() > 2 {
            self.line(pts[pts.len() - 1], pts[0], color);
        }
    }

    /// Un polígono plano (cualquier contorno simple, convexo o no).
    pub fn polygon(&mut self, pts: &[DVec3], color: [f32; 4]) {
        if pts.len() < 3 {
            return;
        }
        let n = newell(pts);
        if n.length_squared() < 1e-24 {
            return;
        }
        let (u, v) = plane_axes(n.normalize());
        let flat: Vec<DVec2> = pts.iter().map(|p| DVec2::new(p.dot(u), p.dot(v))).collect();
        for [a, b, c] in ear_clip(&flat) {
            self.tri(pts[a], pts[b], pts[c], color);
        }
    }

    /// Un prisma: el contorno `base` (un polígono plano) empujado a lo largo de `d`; aristas en sus contornos y esquinas.
    pub fn prism(&mut self, base: &[DVec3], d: DVec3, color: [f32; 4], edge: Option<[f32; 4]>) {
        if base.len() < 3 {
            return;
        }
        let top: Vec<DVec3> = base.iter().map(|p| *p + d).collect();
        let mut bottom: Vec<DVec3> = base.to_vec();
        bottom.reverse();
        self.polygon(&bottom, color);
        self.polygon(&top, color);
        let n = base.len();
        for i in 0..n {
            let j = (i + 1) % n;
            self.quad(base[i], base[j], top[j], top[i], color);
        }
        if let Some(ec) = edge {
            self.polyline(base, true, ec);
            self.polyline(&top, true, ec);
            for i in 0..n {
                self.line(base[i], top[i], ec);
            }
        }
    }

    /// Una caja desde su esquina `o` a lo largo de tres aristas.
    pub fn boxed(
        &mut self,
        o: DVec3,
        a: DVec3,
        b: DVec3,
        c: DVec3,
        color: [f32; 4],
        edge: Option<[f32; 4]>,
    ) {
        self.prism(&[o, o + a, o + a + b, o + b], c, color, edge);
    }

    /// Sólo las aristas de una caja (huecos: conductos, pozos).
    pub fn box_edges(&mut self, o: DVec3, a: DVec3, b: DVec3, c: DVec3, color: [f32; 4]) {
        let base = [o, o + a, o + a + b, o + b];
        let top: Vec<DVec3> = base.iter().map(|p| *p + c).collect();
        self.polyline(&base, true, color);
        self.polyline(&top, true, color);
        for i in 0..4 {
            self.line(base[i], top[i], color);
        }
    }

    /// Un tubo a lo largo de un camino: cuadrado para tamaños chicos alcanza a esta escala; `w` x `h` de sección.
    pub fn tube(&mut self, path: &[DVec3], w: f64, h: f64, color: [f32; 4]) {
        for s in path.windows(2) {
            let (a, b) = (s[0], s[1]);
            let x = b - a;
            if x.length_squared() < 1e-12 {
                continue;
            }
            let x = x.normalize();
            let side = if x.y.abs() > 0.99 {
                DVec3::X
            } else {
                DVec3::Y.cross(x).normalize()
            };
            let up = x.cross(side).normalize();
            let o = a - side * (w / 2.0) - up * (h / 2.0);
            self.boxed(o, side * w, up * h, b - a, color, None);
        }
        self.polyline(path, false, darker(color));
    }

    /// Una placa de nivel de `y0` a `y1` con un contorno y huecos (x, z), aristas en cada contorno.
    pub fn plate(&mut self, outer: &[DVec2], holes: &[Vec<DVec2>], y0: f64, y1: f64, color: [f32; 4], edge: [f32; 4]) {
        let (flat, tris) = triangulate(outer, holes);
        let at = |p: DVec2, y: f64| DVec3::new(p.x, y, p.y);
        for [a, b, c] in tris {
            // (x, z) antihorario mira hacia abajo desde +Y: la cara superior lo conserva, la inferior lo da vuelta
            self.tri(at(flat[a], y1), at(flat[c], y1), at(flat[b], y1), color);
            self.tri(at(flat[a], y0), at(flat[b], y0), at(flat[c], y0), color);
        }
        for ring in std::iter::once(outer).chain(holes.iter().map(|h| h.as_slice())) {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                self.quad(at(a, y0), at(b, y0), at(b, y1), at(a, y1), color);
                self.line(at(a, y0), at(b, y0), edge);
                self.line(at(a, y1), at(b, y1), edge);
                self.line(at(a, y0), at(a, y1), edge);
            }
        }
    }

    /// Un perfil plano con huecos empujado a lo largo de d (`BIMEntityBase.ExtrudeProfile`): contornos (el exterior primero) en el
    /// plano por `o` con ejes u, v.
    pub fn extrude(&mut self, contours: &[Vec<DVec2>], o: DVec3, u: DVec3, v: DVec3, d: DVec3, color: [f32; 4], edge: [f32; 4]) {
        let Some((outer, holes)) = contours.split_first() else { return };
        if outer.len() < 3 {
            return;
        }
        let at = |p: DVec2| o + u * p.x + v * p.y;
        let (flat, tris) = triangulate(outer, holes);
        for [a, b, c] in tris {
            self.tri(at(flat[a]), at(flat[c]), at(flat[b]), color);
            self.tri(at(flat[a]) + d, at(flat[b]) + d, at(flat[c]) + d, color);
        }
        for ring in contours {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (at(ring[i]), at(ring[(i + 1) % n]));
                self.quad(a, b, b + d, a + d, color);
                self.line(a, b, edge);
                self.line(a + d, b + d, edge);
                self.line(a, a + d, edge);
            }
        }
    }

    /// Un triángulo con una normal en cada esquina (sombreado suave).
    pub fn tri_smooth(&mut self, p: [DVec3; 3], n: [DVec3; 3], color: [f32; 4]) {
        for k in 0..3 {
            self.tris.push(Vertex { pos: to_f(p[k]), normal: to_f(n[k]), color, tex: self.tex, uv: [0.0; 2] });
        }
    }

    /// Un tubo redondo a lo largo de un camino (cañerías, conductos): `sides` caras alrededor, suave, una bola en cada
    /// codo para que las uniones cierren, los extremos tapados.
    pub fn round_tube(&mut self, path: &[DVec3], radius: f64, color: [f32; 4]) {
        const SIDES: usize = 10;
        let ring = |c: DVec3, x: DVec3| -> Vec<(DVec3, DVec3)> {
            let side = if x.y.abs() > 0.99 { DVec3::X } else { DVec3::Y.cross(x).normalize() };
            let up = x.cross(side).normalize();
            (0..SIDES)
                .map(|i| {
                    let a = i as f64 / SIDES as f64 * std::f64::consts::TAU;
                    let n = side * a.cos() + up * a.sin();
                    (c + n * radius, n)
                })
                .collect()
        };
        let mut last_dir = None;
        for (k, s) in path.windows(2).enumerate() {
            let (a, b) = (s[0], s[1]);
            let x = b - a;
            if x.length_squared() < 1e-12 {
                continue;
            }
            let x = x.normalize();
            let (ra, rb) = (ring(a, x), ring(b, x));
            for i in 0..SIDES {
                let j = (i + 1) % SIDES;
                self.tri_smooth([ra[i].0, ra[j].0, rb[j].0], [ra[i].1, ra[j].1, rb[j].1], color);
                self.tri_smooth([ra[i].0, rb[j].0, rb[i].0], [ra[i].1, rb[j].1, rb[i].1], color);
            }
            // el comienzo tapado, o una bola donde dobla
            if k == 0 {
                for i in 0..SIDES {
                    self.tri(a, ra[(i + 1) % SIDES].0, ra[i].0, color);
                }
            } else if last_dir.is_some_and(|d: DVec3| d.dot(x) < 0.999) {
                self.ball(a, radius, color);
            }
            if k + 2 == path.len() {
                for i in 0..SIDES {
                    self.tri(b, rb[i].0, rb[(i + 1) % SIDES].0, color);
                }
            }
            last_dir = Some(x);
        }
    }

    /// Una bolita (la unión de un tubo).
    pub fn ball(&mut self, c: DVec3, r: f64, color: [f32; 4]) {
        const U: usize = 10;
        const V: usize = 5;
        let pt = |i: usize, j: usize| {
            let (a, b) = (i as f64 / U as f64 * std::f64::consts::TAU, j as f64 / V as f64 * std::f64::consts::PI - std::f64::consts::FRAC_PI_2);
            let n = DVec3::new(b.cos() * a.cos(), b.sin(), b.cos() * a.sin());
            (c + n * r, n)
        };
        for j in 0..V {
            for i in 0..U {
                let (p00, p10, p01, p11) = (pt(i, j), pt(i + 1, j), pt(i, j + 1), pt(i + 1, j + 1));
                self.tri_smooth([p00.0, p10.0, p11.0], [p00.1, p10.1, p11.1], color);
                self.tri_smooth([p00.0, p11.0, p01.0], [p00.1, p11.1, p01.1], color);
            }
        }
    }

    pub fn extend(&mut self, other: Geo) {
        self.tris.extend(other.tris);
        self.lines.extend(other.lines);
    }
}

pub fn to_f(p: DVec3) -> [f32; 3] {
    [p.x as f32, p.y as f32, p.z as f32]
}

pub fn to_d(p: [f32; 3]) -> DVec3 {
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

pub fn darker(c: [f32; 4]) -> [f32; 4] {
    [c[0] * 0.45, c[1] * 0.45, c[2] * 0.45, 1.0]
}

/// Los colores de Gambas son &HRRGGBB.
pub fn rgb(c: i64) -> [f32; 4] {
    let c = c.max(0) as u32;
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
        1.0,
    ]
}

/// La normal del polígono (Newell), con cualquier sentido de giro.
pub fn newell(pts: &[DVec3]) -> DVec3 {
    let mut n = DVec3::ZERO;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n.x += (a.y - b.y) * (a.z + b.z);
        n.y += (a.z - b.z) * (a.x + b.x);
        n.z += (a.x - b.x) * (a.y + b.y);
    }
    n
}

/// Dos ejes en el plano de normal n, de modo que u x v = n.
pub fn plane_axes(n: DVec3) -> (DVec3, DVec3) {
    let r = if n.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
    let u = r.cross(n).normalize();
    let v = n.cross(u);
    (u, v)
}

/// Recorte de orejas de un polígono simple (cualquier sentido de giro); índices de los triángulos, en el sentido de giro del polígono.
pub fn ear_clip(p: &[DVec2]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return vec![];
    }
    let area: f64 = (0..n).map(|i| p[i].perp_dot(p[(i + 1) % n])).sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < 10 * n {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for k in 0..m {
            let (ia, ib, ic) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (p[ia], p[ib], p[ic]);
            let cr = (b - a).perp_dot(c - b);
            if (cr > 1e-14) != ccw || cr.abs() <= 1e-14 {
                continue;
            }
            let inside = idx
                .iter()
                .any(|&j| {
                    j != ia
                        && j != ib
                        && j != ic
                        && p[j] != a
                        && p[j] != b
                        && p[j] != c
                        && in_tri(p[j], a, b, c)
                });
            if !inside {
                cut = Some(k);
                out.push([ia, ib, ic]);
                break;
            }
        }
        match cut {
            Some(k) => {
                idx.remove(k);
            }
            None => {
                // degenerado: abanico con el resto
                let m = idx.len();
                for k in 1..m - 1 {
                    out.push([idx[0], idx[k], idx[k + 1]]);
                }
                return out;
            }
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Un polígono con huecos en triángulos (el earcut de mapbox, como el `Earcut` de Gambas): los puntos (el exterior primero,
/// luego los de cada hueco) y triángulos antihorarios en (x, y).
pub fn triangulate(outer: &[DVec2], holes: &[Vec<DVec2>]) -> (Vec<DVec2>, Vec<[usize; 3]>) {
    let mut pts: Vec<DVec2> = outer.to_vec();
    let mut starts = Vec::new();
    for h in holes.iter().filter(|h| h.len() >= 3) {
        starts.push(pts.len());
        pts.extend_from_slice(h);
    }
    let flat: Vec<f64> = pts.iter().flat_map(|p| [p.x, p.y]).collect();
    let idx = earcutr::earcut(&flat, &starts, 2).unwrap_or_default();
    let tris = idx
        .chunks_exact(3)
        .map(|t| {
            let (a, b, c) = (t[0], t[1], t[2]);
            if (pts[b] - pts[a]).perp_dot(pts[c] - pts[a]) < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            }
        })
        .collect();
    (pts, tris)
}

/// Un polígono con huecos como un solo contorno (la eliminación de huecos de earcut): cada hueco unido al contorno por un
/// puente desde su punto más a la derecha. Devuelve el contorno (antihorario, huecos horarios) para [`ear_clip`], y para cada
/// uno de sus puntos el índice del punto de entrada (el contorno primero, luego los de cada hueco en orden).
pub fn bridge_holes(outer: &[DVec2], holes: &[Vec<DVec2>]) -> (Vec<DVec2>, Vec<usize>) {
    let signed = |p: &[DVec2]| -> f64 { (0..p.len()).map(|i| p[i].perp_dot(p[(i + 1) % p.len()])).sum() };
    let mut poly: Vec<(DVec2, usize)> = outer.iter().copied().zip(0..).collect();
    if signed(outer) < 0.0 {
        poly.reverse();
    }
    let mut start = outer.len();
    let mut hs: Vec<Vec<(DVec2, usize)>> = Vec::new();
    for h in holes {
        let mut v: Vec<(DVec2, usize)> = h.iter().copied().zip(start..).collect();
        start += h.len();
        if h.len() < 3 {
            continue;
        }
        if signed(h) > 0.0 {
            v.reverse();
        }
        hs.push(v);
    }
    let max_x = |h: &[(DVec2, usize)]| h.iter().map(|p| p.0.x).fold(f64::MIN, f64::max);
    hs.sort_by(|a, b| max_x(b).total_cmp(&max_x(a)));
    for h in hs {
        let m = (0..h.len()).max_by(|&i, &j| h[i].0.x.total_cmp(&h[j].0.x)).unwrap();
        let mp = h[m].0;
        // la arista más cercana a la derecha de M a lo largo de +x
        let mut best: Option<(f64, usize)> = None;
        let n = poly.len();
        for i in 0..n {
            let (a, b) = (poly[i].0, poly[(i + 1) % n].0);
            if (a.y > mp.y) == (b.y > mp.y) {
                continue;
            }
            let x = a.x + (mp.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if x >= mp.x - 1e-12 && best.is_none_or(|(bx, _)| x < bx) {
                let k = if a.x > b.x { i } else { (i + 1) % n };
                best = Some((x, k));
            }
        }
        let Some((ix, mut k)) = best else { continue };
        // un vértice dentro del triángulo M, I, P ve mejor a M: el de menor ángulo respecto del rayo
        let ip = DVec2::new(ix, mp.y);
        let pk = poly[k].0;
        let mut best_angle = f64::MAX;
        for (j, q) in poly.iter().enumerate() {
            if j == k || q.0 == pk {
                continue;
            }
            if in_tri(q.0, mp, ip, pk) || in_tri(q.0, mp, pk, ip) {
                let d = q.0 - mp;
                if d.x <= 0.0 {
                    continue;
                }
                let ang = (d.y / d.x).abs();
                if ang < best_angle {
                    best_angle = ang;
                    k = j;
                }
            }
        }
        let mut joined: Vec<(DVec2, usize)> = Vec::with_capacity(poly.len() + h.len() + 2);
        joined.extend_from_slice(&poly[..=k]);
        for t in 0..=h.len() {
            joined.push(h[(m + t) % h.len()]);
        }
        joined.push(poly[k]);
        joined.extend_from_slice(&poly[k + 1..]);
        poly = joined;
    }
    poly.into_iter().unzip()
}

fn in_tri(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let d1 = (b - a).perp_dot(p - a);
    let d2 = (c - b).perp_dot(p - b);
    let d3 = (a - c).perp_dot(p - c);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_with_two_holes() {
        let sq = |x: f64, z: f64, s: f64| {
            vec![
                DVec2::new(x, z),
                DVec2::new(x + s, z),
                DVec2::new(x + s, z + s),
                DVec2::new(x, z + s),
            ]
        };
        let outer = sq(0.0, 0.0, 10.0);
        let holes = vec![sq(2.0, 2.0, 1.0), sq(6.0, 5.0, 2.0)];
        let (flat, _) = bridge_holes(&outer, &holes);
        let area: f64 = ear_clip(&flat)
            .iter()
            .map(|[a, b, c]| ((flat[*b] - flat[*a]).perp_dot(flat[*c] - flat[*a]) / 2.0).abs())
            .sum();
        assert!((area - (100.0 - 1.0 - 4.0)).abs() < 1e-9, "{area}");
    }

    /// Dos huecos cerca de la misma arista (los pozos del proyecto base en una losa de 4 x 5) dejan su área abierta.
    #[test]
    fn two_holes_by_an_edge() {
        let r = |x0: f64, z0: f64, x1: f64, z1: f64| vec![DVec2::new(x0, z0), DVec2::new(x1, z0), DVec2::new(x1, z1), DVec2::new(x0, z1)];
        let outer = r(4.0, 0.0, 8.0, 5.0);
        let holes = vec![r(7.4, 1.95, 7.8, 2.25), r(7.45, 4.45, 7.75, 4.75)];
        let (flat, tris) = triangulate(&outer, &holes);
        let area: f64 = tris.iter().map(|[a, b, c]| (flat[*b] - flat[*a]).perp_dot(flat[*c] - flat[*a]) / 2.0).sum();
        assert!((area - (20.0 - 0.12 - 0.09)).abs() < 1e-9, "{area}");
        // ningún triángulo cubre el medio de un hueco
        for c in [DVec2::new(7.6, 2.1), DVec2::new(7.6, 4.6)] {
            assert!(!tris.iter().any(|[a, b, d]| in_tri(c, flat[*a], flat[*b], flat[*d])), "a triangle covers {c}");
        }
    }
}
