//! Interaction of a rectangular reinforced concrete section under axial load and biaxial bending (CIRSOC 201-2005,
//! 10.2 and 9.3.2: rectangular stress block, εcu = 0,003, φ from the net tensile strain). Units: N, mm, MPa.
//!
//! Axes as in sumi-struct3d: the section is `dy` deep along the local y axis and `dz` wide along z; `Mz` bends about z
//! (strain varies along y), `My` about y. Compression is positive.

const ECU: f64 = 0.003;
const ES: f64 = 200_000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub y: f64,
    pub z: f64,
    pub area: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub dy: f64,
    pub dz: f64,
    pub fc: f64,
    pub fy: f64,
    pub bars: Vec<Bar>,
    /// φ for compression-controlled sections: 0,65 (ties), 0,70 (spirals).
    pub phi_c: f64,
}

fn beta1(fc: f64) -> f64 {
    if fc <= 30.0 { 0.85 } else { (0.85 - 0.05 * (fc - 30.0) / 7.0).max(0.65) } // 10.2.7.3
}

impl Section {
    pub fn ag(&self) -> f64 {
        self.dy * self.dz
    }

    pub fn ast(&self) -> f64 {
        self.bars.iter().map(|b| b.area).sum()
    }

    /// P0 = 0,85 f'c (Ag - Ast) + fy Ast.
    pub fn p0(&self) -> f64 {
        0.85 * self.fc * (self.ag() - self.ast()) + self.fy * self.ast()
    }

    /// φ Pn,max for a tied column (10-2).
    pub fn phi_pn_max(&self) -> f64 {
        0.80 * self.phi_c * self.p0()
    }

    /// The section's nominal strength for a neutral axis whose compression side faces the direction `alpha` (radians,
    /// from the y axis towards z) and depth `c` from the extreme compression fibre: (P, Mz, My, net tensile strain).
    pub fn nominal(&self, alpha: f64, c: f64) -> (f64, f64, f64, f64) {
        let (ca, sa) = (alpha.cos(), alpha.sin());
        let (hy, hz) = (self.dy / 2.0, self.dz / 2.0);
        let corners = [(-hy, -hz), (hy, -hz), (hy, hz), (-hy, hz)];
        let tmax = corners.iter().map(|(y, z)| y * ca + z * sa).fold(f64::MIN, f64::max);
        let a = (beta1(self.fc) * c).min(2.0 * (hy * ca.abs() + hz * sa.abs()));
        // concrete in the block: the rectangle clipped by t >= tmax - a
        let t0 = tmax - a;
        let mut poly: Vec<(f64, f64)> = Vec::with_capacity(6);
        for i in 0..4 {
            let (p, q) = (corners[i], corners[(i + 1) % 4]);
            let (tp, tq) = (p.0 * ca + p.1 * sa - t0, q.0 * ca + q.1 * sa - t0);
            if tp >= 0.0 {
                poly.push(p);
            }
            if (tp >= 0.0) != (tq >= 0.0) {
                let u = tp / (tp - tq);
                poly.push((p.0 + u * (q.0 - p.0), p.1 + u * (q.1 - p.1)));
            }
        }
        let (mut area, mut cy, mut cz) = (0.0, 0.0, 0.0);
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let cr = p.0 * q.1 - q.0 * p.1;
            area += cr;
            cy += (p.0 + q.0) * cr;
            cz += (p.1 + q.1) * cr;
        }
        area /= 2.0;
        let (mut p_n, mut mz, mut my) = (0.0, 0.0, 0.0);
        if area.abs() > 1e-9 {
            let (yc, zc) = (cy / (6.0 * area), cz / (6.0 * area));
            let cc = 0.85 * self.fc * area;
            p_n += cc;
            mz += cc * yc;
            my += cc * zc;
        }
        let mut eps_t_net = f64::MAX;
        for b in &self.bars {
            let t = b.y * ca + b.z * sa;
            let eps = ECU * (t - (tmax - c)) / c;
            let mut fs = (ES * eps).clamp(-self.fy, self.fy);
            if t >= t0 {
                fs -= 0.85 * self.fc; // the concrete the bar displaces
            }
            let f = fs * b.area;
            p_n += f;
            mz += f * b.y;
            my += f * b.z;
            eps_t_net = eps_t_net.min(eps);
        }
        (p_n, mz, my, -eps_t_net)
    }

    /// φ from the net tensile strain of the extreme steel (9.3.2.2): 0,65 up to 0,002, 0,90 from 0,005, linear between.
    pub fn phi(&self, eps_t: f64) -> f64 {
        let ey = if self.fy <= 420.0 { 0.002 } else { self.fy / ES };
        if eps_t <= ey {
            self.phi_c
        } else if eps_t >= 0.005 {
            0.9
        } else {
            self.phi_c + (0.9 - self.phi_c) * (eps_t - ey) / (0.005 - ey)
        }
    }
}

/// The design strength surface: for every direction of the neutral axis, the curve of (φPn, φMz, φMy) as the depth of
/// the neutral axis grows (and with it φPn).
pub struct Surface {
    curves: Vec<Vec<[f64; 3]>>,
    p_max: f64,
}

impl Surface {
    pub fn new(s: &Section) -> Surface {
        const NA: usize = 72;
        const NC: usize = 70;
        let mut curves = Vec::with_capacity(NA);
        for i in 0..NA {
            let alpha = 2.0 * std::f64::consts::PI * i as f64 / NA as f64;
            let h = {
                let (ca, sa) = (alpha.cos().abs(), alpha.sin().abs());
                s.dy * ca + s.dz * sa
            };
            let mut v = Vec::with_capacity(NC + 1);
            for k in 0..=NC {
                // from a sliver of compression to far beyond the section (pure compression)
                let c = h * 0.01 * (800f64).powf(k as f64 / NC as f64);
                let (p, mz, my, et) = s.nominal(alpha, c);
                let phi = s.phi(et);
                v.push([phi * p, phi * mz, phi * my]);
            }
            curves.push(v);
        }
        Surface { curves, p_max: s.phi_pn_max() }
    }

    /// The (φMz, φMy) contour at the axial load `pu` (compression positive), or `None` if `pu` is outside what the
    /// section can carry (over φPn,max, or more tension than φ As fy).
    fn contour(&self, pu: f64) -> Option<Vec<(f64, f64)>> {
        if pu > self.p_max {
            return None;
        }
        let mut out = Vec::with_capacity(self.curves.len());
        for v in &self.curves {
            let k = v.iter().position(|p| p[0] >= pu)?;
            if k == 0 {
                if v[0][0] > pu + 1e-6 {
                    return None;
                }
                out.push((v[0][1], v[0][2]));
            } else {
                let (a, b) = (v[k - 1], v[k]);
                let u = if (b[0] - a[0]).abs() < 1e-9 { 0.0 } else { (pu - a[0]) / (b[0] - a[0]) };
                out.push((a[1] + u * (b[1] - a[1]), a[2] + u * (b[2] - a[2])));
            }
        }
        Some(out)
    }

    /// Demand over capacity for `pu` and the moments `mz`, `my`: along the ray of the moment, at the same axial load.
    /// Over 1 means the section fails; `f64::INFINITY` when the axial load alone is out of reach.
    pub fn ratio(&self, pu: f64, mz: f64, my: f64) -> f64 {
        let axial = if pu > 0.0 { pu / self.p_max } else { 0.0 };
        let Some(poly) = self.contour(pu) else { return f64::INFINITY };
        let m = mz.hypot(my);
        if m < 1.0 {
            return axial;
        }
        let (dy, dz) = (mz / m, my / m);
        let mut r_cap = 0.0f64;
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            // ray t (dy, dz) meets the segment p + u (q - p)
            let (ex, ey) = (q.0 - p.0, q.1 - p.1);
            let den = dy * ey - dz * ex;
            if den.abs() < 1e-12 {
                continue;
            }
            let t = (p.0 * ey - p.1 * ex) / den;
            let u = (p.0 * dz - p.1 * dy) / den;
            if t > 0.0 && (-1e-9..=1.0 + 1e-9).contains(&u) {
                r_cap = r_cap.max(t);
            }
        }
        if r_cap <= 0.0 {
            return f64::INFINITY;
        }
        (m / r_cap).max(axial)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 300 x 300, f'c 25, ADN 420, 8 bars Ø20 (three per face) with 40 mm to their centres.
    pub fn square() -> Section {
        let a = 314.159_265_4;
        let (o, m) = (110.0, 0.0);
        let pts = [(-o, -o), (m, -o), (o, -o), (-o, m), (o, m), (-o, o), (m, o), (o, o)];
        Section { dy: 300.0, dz: 300.0, fc: 25.0, fy: 420.0, bars: pts.iter().map(|&(y, z)| Bar { y, z, area: a }).collect(), phi_c: 0.65 }
    }

    #[test]
    fn pure_compression_and_tension() {
        let s = square();
        let ast = 8.0 * 314.159_265_4;
        let p0 = 0.85 * 25.0 * (90_000.0 - ast) + 420.0 * ast;
        assert!((s.p0() - p0).abs() < 1.0);
        // far beyond the section: P0
        let (p, mz, my, _) = s.nominal(0.0, 1e6);
        assert!((p - p0).abs() / p0 < 1e-6 && mz.abs() < 1.0 && my.abs() < 1.0, "{p} {p0}");
        // sliver: tension yielding of every bar (the concrete block is ~0)
        let (p, _, _, et) = s.nominal(0.0, 1.0);
        assert!((p + 420.0 * ast).abs() / (420.0 * ast) < 0.07 && et > 0.005, "{p} {et}");
    }

    #[test]
    fn balanced_point_against_a_one_axis_hand_calculation() {
        let s = square();
        // bending about z, compression at +y (alpha = 0), d = 150 + 110 = 260, balanced c = 0.003 d / (0.003 + 0.0021)
        let d = 260.0;
        let cb = 0.003 * d / (0.003 + 0.002);
        let (p, mz, _, et) = s.nominal(0.0, cb);
        // hand: a = 0,85 cb; Cc = 0,85 f'c a b; bars: top (y = +110, three: 3 A) compression at d' = 40 from the face;
        // middle (2 bars at y = 0) and bottom (3 bars at y = -110)
        let a = 0.85 * cb;
        let ab = 314.159_265_4;
        let eps = |y: f64| 0.003 * (y - (150.0 - cb)) / cb; // t - (tmax - c), t = y
        let fs = |y: f64| (200_000.0 * eps(y)).clamp(-420.0, 420.0);
        let cc = 0.85 * 25.0 * a * 300.0;
        let mut f = cc;
        let mut m = cc * (150.0 - a / 2.0);
        for (y, n) in [(110.0, 3.0), (0.0, 2.0), (-110.0, 3.0)] {
            let mut st = fs(y);
            if y >= 150.0 - a {
                st -= 0.85 * 25.0;
            }
            f += n * ab * st;
            m += n * ab * st * y;
        }
        // the moment of the block is about the centroid: its centre is at y = 150 - a/2
        assert!((p - f).abs() < 1.0, "{p} {f}");
        assert!((mz - m).abs() < 1e3, "{mz} {m}");
        assert!((et - 0.002).abs() < 1e-6, "{et}");
    }

    #[test]
    fn symmetric_and_monotonic() {
        let s = square();
        let sf = Surface::new(&s);
        // capacity is the same in both axes and in both signs
        let r1 = sf.ratio(600_000.0, 40e6, 0.0);
        let r2 = sf.ratio(600_000.0, 0.0, 40e6);
        let r3 = sf.ratio(600_000.0, -40e6, 0.0);
        assert!((r1 - r2).abs() < 1e-6 && (r1 - r3).abs() < 1e-6, "{r1} {r2} {r3}");
        // biaxial is worse than either axis alone with the same component
        let rb = sf.ratio(600_000.0, 40e6, 40e6);
        assert!(rb > r1);
        // more moment, higher ratio; capacity at the ratio 1 point
        assert!(sf.ratio(600_000.0, 80e6, 0.0) > 2.0 * r1 * 0.9);
        // axial over the cap, and tension beyond the steel, are unreachable
        assert!(sf.ratio(1e9, 0.0, 0.0).is_infinite());
        assert!(sf.ratio(-5e6, 0.0, 0.0).is_infinite());
        // axial only: ratio is P / phiPn,max
        let p = 0.5 * s.phi_pn_max();
        assert!((sf.ratio(p, 0.0, 0.0) - 0.5).abs() < 1e-9);
    }
}
