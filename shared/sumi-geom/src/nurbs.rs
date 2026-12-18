//! Superficies NURBS (`NurbsSurface`, el `"nurbs"` de la entidad NURBSSURFACE) y ajustar una a caras de una MESH
//! (`NurbsFit`, Cmd NURBSFIT): una B-spline (pesos 1, nudos uniformes con extremos sujetos) de nU x nV puntos de control,
//! grado 3 (menos con pocos puntos), lo más cercana que pueda a muestras de las caras (sus vértices, el medio de cada
//! lado y el centro de cada cara), parametrizada proyectándolas sobre el plano medio de las caras, u a lo largo de la
//! dirección más larga de la región; un poco de suavizado entre puntos de control vecinos hace que siempre se pueda resolver.

use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Una superficie NURBS de producto tensorial; el punto de control (iu, iv) está en `control_points[(iv * count_u + iu) * 3]`
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NurbsSurface {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "CountU")]
    pub count_u: usize,
    #[serde(rename = "CountV")]
    pub count_v: usize,
    #[serde(rename = "KnotsU")]
    pub knots_u: Vec<f64>,
    #[serde(rename = "KnotsV")]
    pub knots_v: Vec<f64>,
    #[serde(rename = "DegreeU")]
    pub degree_u: usize,
    #[serde(rename = "DegreeV")]
    pub degree_v: usize,
    /// Uno por punto de control; vacío = todos 1
    #[serde(rename = "Weights")]
    pub weights: Vec<f64>,
    /// Segmentos a dibujar, 0 = automático
    #[serde(rename = "SamplesU")]
    pub samples_u: usize,
    #[serde(rename = "SamplesV")]
    pub samples_v: usize,
    #[serde(rename = "ControlPoints")]
    pub control_points: Vec<f64>,
}

/// Nudos uniformes con extremos sujetos para n puntos de grado p (`puntos.UniformKnots`)
pub fn uniform_knots(n: usize, p: usize) -> Vec<f64> {
    if n <= p {
        return vec![];
    }
    let mut k = vec![0.0; p + 1];
    k.extend((1..n - p).map(|i| i as f64 / (n - p) as f64));
    k.extend(std::iter::repeat_n(1.0, p + 1));
    k
}

/// Un punto de una B-spline de puntos de control de `d` valores en t (de Boor; `puntos.DeBoor` sin pesos)
fn de_boor(t: f64, p: usize, d: usize, pts: &[f64], knots: &[f64]) -> Vec<f64> {
    let n = pts.len() / d;
    if n <= p || knots.len() < n + p + 1 {
        return vec![];
    }
    let k = if t >= knots[n] {
        let mut k = n - 1;
        while k > p && knots[k] >= knots[n] {
            k -= 1;
        }
        k
    } else {
        let mut k = p;
        while k < n - 1 && knots[k + 1] <= t {
            k += 1;
        }
        k
    };
    let mut v: Vec<Vec<f64>> = (0..=p).map(|j| pts[(j + k - p) * d..(j + k - p + 1) * d].to_vec()).collect();
    for r in 1..=p {
        for j in (r..=p).rev() {
            let i = j + k - p;
            let den = knots[i + p + 1 - r] - knots[i];
            let alpha = if den == 0.0 { 0.0 } else { (t - knots[i]) / den };
            for c in 0..d {
                v[j][c] = (1.0 - alpha) * v[j - 1][c] + alpha * v[j][c];
            }
        }
    }
    v[p].clone()
}

impl NurbsSurface {
    /// La superficie en una grilla de (nu + 1) x (nv + 1) puntos, en filas de v (`Tessellate`)
    pub fn tessellate(&self, nu: usize, nv: usize) -> Vec<DVec3> {
        let (cu, cv) = (self.count_u, self.count_v);
        if cu < 2 || cv < 2 || self.control_points.len() < cu * cv * 3 {
            return vec![];
        }
        let (nu, nv) = (nu.max(1), nv.max(1));
        let pu = self.degree_u.min(cu - 1).max(1);
        let pv = self.degree_v.min(cv - 1).max(1);
        let ku = if self.knots_u.len() == cu + pu + 1 { self.knots_u.clone() } else { uniform_knots(cu, pu) };
        let kv = if self.knots_v.len() == cv + pv + 1 { self.knots_v.clone() } else { uniform_knots(cv, pv) };
        // filas en coordenadas homogéneas (exacto también para superficies racionales)
        let rows: Vec<Vec<f64>> = (0..cv)
            .map(|iv| {
                (0..cu)
                    .flat_map(|iu| {
                        let k = iv * cu + iu;
                        let w = if self.weights.len() == cu * cv { self.weights[k] } else { 1.0 };
                        [self.control_points[k * 3] * w, self.control_points[k * 3 + 1] * w, self.control_points[k * 3 + 2] * w, w]
                    })
                    .collect()
            })
            .collect();
        let cols: Vec<Vec<f64>> = (0..=nu)
            .map(|i| {
                let u = ku[pu] + (ku[cu] - ku[pu]) * i as f64 / nu as f64;
                rows.iter().flat_map(|r| de_boor(u, pu, 4, r, &ku)).collect()
            })
            .collect();
        let mut out = Vec::with_capacity((nu + 1) * (nv + 1));
        for j in 0..=nv {
            let v = kv[pv] + (kv[cv] - kv[pv]) * j as f64 / nv as f64;
            for col in &cols {
                let p = de_boor(v, pv, 4, col, &kv);
                if p.len() < 4 {
                    return vec![];
                }
                let w = if p[3] == 0.0 { 1.0 } else { p[3] };
                out.push(DVec3::new(p[0] / w, p[1] / w, p[2] / w));
            }
        }
        out
    }

    /// Segmentos a lo largo de u (o v) desde el polígono de control más largo en ese sentido (8 a 48, unos 0,1 m cada uno)
    pub fn auto_samples(&self, in_u: bool) -> usize {
        let cp = |k: usize| DVec3::new(self.control_points[k], self.control_points[k + 1], self.control_points[k + 2]);
        let (outer, inner) = if in_u { (self.count_v, self.count_u) } else { (self.count_u, self.count_v) };
        let mut best = 0.0f64;
        for a in 0..outer {
            let mut len = 0.0;
            for b in 0..inner.saturating_sub(1) {
                let (k1, k2) = if in_u { ((a * self.count_u + b) * 3, (a * self.count_u + b) * 3 + 3) } else { ((b * self.count_u + a) * 3, (b * self.count_u + a) * 3 + self.count_u * 3) };
                if k2 + 2 < self.control_points.len() {
                    len += cp(k1).distance(cp(k2));
                }
            }
            best = best.max(len);
        }
        ((best / 0.1) as usize).clamp(8, 48)
    }

    /// Sus caras para dibujar: cuadriláteros de la grilla teselada
    pub fn faces(&self) -> Vec<Vec<DVec3>> {
        let nu = if self.samples_u > 0 { self.samples_u } else { self.auto_samples(true) };
        let nv = if self.samples_v > 0 { self.samples_v } else { self.auto_samples(false) };
        let g = self.tessellate(nu, nv);
        if g.is_empty() {
            return vec![];
        }
        let at = |i: usize, j: usize| g[j * (nu + 1) + i];
        let mut out = Vec::new();
        for j in 0..nv {
            for i in 0..nu {
                out.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        out
    }
}

/// Las n funciones base de B-spline de grado p en t (Cox-de Boor) con nudos k (n + p + 1)
pub fn basis(k: &[f64], n: usize, p: usize, t: f64) -> Vec<f64> {
    let mut r = vec![0.0; n];
    if t >= k[k.len() - 1] {
        r[n - 1] = 1.0;
        return r;
    }
    let t = t.max(k[0]);
    let mut b = vec![0.0; n + p];
    for i in 0..n + p {
        if t >= k[i] && t < k[i + 1] {
            b[i] = 1.0;
        }
    }
    for d in 1..=p {
        for i in 0..n + p - d {
            let a = if k[i + d] - k[i] > 0.0 { (t - k[i]) / (k[i + d] - k[i]) * b[i] } else { 0.0 };
            let c = if k[i + d + 1] - k[i + 1] > 0.0 { (k[i + d + 1] - t) / (k[i + d + 1] - k[i + 1]) * b[i + 1] } else { 0.0 };
            b[i] = a + c;
        }
    }
    r.copy_from_slice(&b[..n]);
    r
}

/// El punto en (u, v) de una superficie con pesos 1
pub fn evaluate(s: &NurbsSurface, u: f64, v: f64) -> DVec3 {
    let bu = basis(&s.knots_u, s.count_u, s.degree_u, u);
    let bv = basis(&s.knots_v, s.count_v, s.degree_v, v);
    let mut p = DVec3::ZERO;
    for iv in 0..s.count_v {
        if bv[iv] == 0.0 {
            continue;
        }
        for iu in 0..s.count_u {
            if bu[iu] == 0.0 {
                continue;
            }
            let k = (iv * s.count_u + iu) * 3;
            p += DVec3::new(s.control_points[k], s.control_points[k + 1], s.control_points[k + 2]) * (bu[iu] * bv[iv]);
        }
    }
    p
}

/// +1 o -1 por cara, para que los vecinos (que comparten una arista por posición) giren igual
fn signs(faces: &[Vec<DVec3>]) -> Vec<f64> {
    let key = |p: DVec3| ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64, (p.z * 1e5).round() as i64);
    let keys: Vec<Vec<(i64, i64, i64)>> = faces.iter().map(|f| f.iter().map(|p| key(*p)).collect()).collect();
    let mut edges: HashMap<((i64, i64, i64), (i64, i64, i64)), Vec<usize>> = HashMap::new();
    let ek = |a: (i64, i64, i64), b: (i64, i64, i64)| if a < b { (a, b) } else { (b, a) };
    for (f, k) in keys.iter().enumerate() {
        for j in 0..k.len() {
            edges.entry(ek(k[j], k[(j + 1) % k.len()])).or_default().push(f);
        }
    }
    let follows = |k: &[(i64, i64, i64)], a, b| k.iter().position(|x| *x == a).is_some_and(|j| k[(j + 1) % k.len()] == b);
    let mut sign = vec![0.0; faces.len()];
    for f in 0..faces.len() {
        if sign[f] != 0.0 {
            continue;
        }
        sign[f] = 1.0;
        let mut queue = std::collections::VecDeque::from([f]);
        while let Some(g) = queue.pop_front() {
            let k = &keys[g];
            for j in 0..k.len() {
                let (a, b) = (k[j], k[(j + 1) % k.len()]);
                for &h in &edges[&ek(a, b)] {
                    if h == g || sign[h] != 0.0 {
                        continue;
                    }
                    sign[h] = if follows(&keys[h], a, b) { -sign[g] } else { sign[g] };
                    queue.push_back(h);
                }
            }
        }
    }
    sign
}

/// La superficie ajustada, su desviación mayor y cuadrática media respecto de las muestras
pub fn fit(faces: &[Vec<DVec3>], nu: usize, nv: usize, degree: usize) -> Result<(NurbsSurface, f64, f64), String> {
    if nu < 2 || nv < 2 {
        return Err("The density must be at least 2".into());
    }
    if nu * nv > 400 {
        return Err("The density is too high (at most 400 control points)".into());
    }
    if faces.is_empty() {
        return Err("No faces".into());
    }
    let sign = signs(faces);
    let mut samples: Vec<DVec3> = Vec::new();
    let mut normals: Vec<DVec3> = Vec::new();
    let mut n = DVec3::ZERO;
    for (fi, f) in faces.iter().enumerate() {
        if f.len() < 3 {
            continue;
        }
        let mut an = DVec3::ZERO;
        for j in 0..f.len() {
            let (p, q) = (f[j], f[(j + 1) % f.len()]);
            an += DVec3::new((p.y - q.y) * (p.z + q.z), (p.z - q.z) * (p.x + q.x), (p.x - q.x) * (p.y + q.y));
        }
        if an.length() < 1e-12 {
            continue;
        }
        let an = an * sign[fi];
        normals.push(an);
        n += an;
        let mut c = DVec3::ZERO;
        for j in 0..f.len() {
            let (p, q) = (f[j], f[(j + 1) % f.len()]);
            samples.push(p);
            samples.push((p + q) / 2.0);
            c += p / f.len() as f64;
        }
        samples.push(c);
    }
    if samples.len() < 4 {
        return Err("The faces have no area".into());
    }
    let area: f64 = normals.iter().map(|p| p.length()).sum();
    if n.length() < 0.1 * area {
        return Err("The faces surround a volume: pick a region that is seen from one side".into());
    }
    let n = n.normalize();
    if normals.iter().any(|p| p.normalize().dot(n) < 0.1) {
        return Err("Some faces are too steep to fit as one patch: pick a region that is seen from one side".into());
    }
    // en el plano, la dirección más larga (componentes principales en 2D) es u
    let (ax, ay) = crate::imprint::axes(n);
    let c = samples.iter().fold(DVec3::ZERO, |a, p| a + *p / samples.len() as f64);
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in &samples {
        let (x, y) = ((*p - c).dot(ax), (*p - c).dot(ay));
        sxx += x * x;
        syy += y * y;
        sxy += x * y;
    }
    // el término cruzado de una región simétrica es ruido de redondeo: como -0, así la dirección no depende de su signo (la
    // elección de Gambas en un cuarto de vuelta)
    let sxy = if sxy.abs() < 1e-9 * (sxx + syy) { -0.0 } else { sxy };
    let th = (2.0 * sxy).atan2(sxx - syy) / 2.0;
    let pax = ax * th.cos() + ay * th.sin();
    let pay = n.cross(pax);
    let mut us: Vec<f64> = samples.iter().map(|p| (*p - c).dot(pax)).collect();
    let mut vs: Vec<f64> = samples.iter().map(|p| (*p - c).dot(pay)).collect();
    let (x0, x1) = us.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    let (y0, y1) = vs.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    if x1 - x0 < 1e-9 || y1 - y0 < 1e-9 {
        return Err("The faces are too thin to fit a surface".into());
    }
    for u in &mut us {
        *u = (*u - x0) / (x1 - x0);
    }
    for v in &mut vs {
        *v = (*v - y0) / (y1 - y0);
    }
    // las ecuaciones normales
    let pu = degree.min(nu - 1).max(1);
    let pv = degree.min(nv - 1).max(1);
    let (ku, kv) = (uniform_knots(nu, pu), uniform_knots(nv, pv));
    let m = nu * nv;
    let mut a = vec![0.0; m * m];
    let (mut bx, mut by, mut bz) = (vec![0.0; m], vec![0.0; m], vec![0.0; m]);
    for (i, p) in samples.iter().enumerate() {
        let (bu, bv) = (basis(&ku, nu, pu, us[i]), basis(&kv, nv, pv, vs[i]));
        let mut ix = Vec::new();
        for iv in 0..nv {
            if bv[iv] == 0.0 {
                continue;
            }
            for iu in 0..nu {
                if bu[iu] == 0.0 {
                    continue;
                }
                ix.push((iv * nu + iu, bu[iu] * bv[iv]));
            }
        }
        for &(k, w) in &ix {
            bx[k] += w * p.x;
            by[k] += w * p.y;
            bz[k] += w * p.z;
            for &(k2, w2) in &ix {
                a[k * m + k2] += w * w2;
            }
        }
    }
    // suavizado: un poco de la diferencia entre vecinos
    let trace: f64 = (0..m).map(|i| a[i * m + i]).sum();
    let lambda = 1e-6 * trace / m as f64 + 1e-12;
    let mut add_pair = |k1: usize, k2: usize| {
        a[k1 * m + k1] += lambda;
        a[k2 * m + k2] += lambda;
        a[k1 * m + k2] -= lambda;
        a[k2 * m + k1] -= lambda;
    };
    for iv in 0..nv {
        for iu in 0..nu {
            let k = iv * nu + iu;
            if iu < nu - 1 {
                add_pair(k, k + 1);
            }
            if iv < nv - 1 {
                add_pair(k, k + nu);
            }
        }
    }
    // Gauss con pivoteo parcial, tres lados derechos
    for i in 0..m {
        let mut p = i;
        let mut best = a[i * m + i].abs();
        for j in i + 1..m {
            if a[j * m + i].abs() > best {
                best = a[j * m + i].abs();
                p = j;
            }
        }
        if best < 1e-14 {
            return Err("The fit has no solution: try a lower density".into());
        }
        if p != i {
            for k in 0..m {
                a.swap(i * m + k, p * m + k);
            }
            bx.swap(i, p);
            by.swap(i, p);
            bz.swap(i, p);
        }
        for j in i + 1..m {
            let f = a[j * m + i] / a[i * m + i];
            if f == 0.0 {
                continue;
            }
            for k in i..m {
                a[j * m + k] -= f * a[i * m + k];
            }
            bx[j] -= f * bx[i];
            by[j] -= f * by[i];
            bz[j] -= f * bz[i];
        }
    }
    for i in (0..m).rev() {
        for k in i + 1..m {
            bx[i] -= a[i * m + k] * bx[k];
            by[i] -= a[i * m + k] * by[k];
            bz[i] -= a[i * m + k] * bz[k];
        }
        bx[i] /= a[i * m + i];
        by[i] /= a[i * m + i];
        bz[i] /= a[i * m + i];
    }
    let s = NurbsSurface {
        name: "NurbsSurface".into(),
        count_u: nu,
        count_v: nv,
        degree_u: pu,
        degree_v: pv,
        knots_u: ku,
        knots_v: kv,
        control_points: (0..m).flat_map(|k| [bx[k], by[k], bz[k]]).collect(),
        ..Default::default()
    };
    let (mut max, mut sum) = (0.0f64, 0.0);
    for (i, p) in samples.iter().enumerate() {
        let d = evaluate(&s, us[i], vs[i]).distance(*p);
        max = max.max(d);
        sum += d * d;
    }
    Ok((s, max, (sum / samples.len() as f64).sqrt()))
}
