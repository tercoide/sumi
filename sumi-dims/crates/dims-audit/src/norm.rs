//! CIRSOC 201-2005 constants and formulas of the auditor, written down on their own (see the crate's rules).

pub const PHI_TENSION: f64 = 0.90;
pub const PHI_SHEAR: f64 = 0.75;
pub const PHI_COMPRESSION_TIES: f64 = 0.65;
/// 9.3.2.2: strain limits of the sections controlled by compression and by tension.
pub const EPS_COMPRESSION: f64 = 0.002;
pub const EPS_TENSION: f64 = 0.005;
pub const EPS_CU: f64 = 0.003;
pub const ES: f64 = 200_000.0;

/// 10.2.7.3
pub fn beta1(fc: f64) -> f64 {
    if fc <= 28.0 {
        0.85
    } else {
        (0.85 - 0.05 * (fc - 28.0) / 7.0).max(0.65)
    }
}

/// 9.3.2: φ of a section from the strain of its extreme tension steel (ties).
pub fn phi_of(et: f64) -> f64 {
    if et >= EPS_TENSION {
        PHI_TENSION
    } else if et <= EPS_COMPRESSION {
        PHI_COMPRESSION_TIES
    } else {
        PHI_COMPRESSION_TIES + (et - EPS_COMPRESSION) * (PHI_TENSION - PHI_COMPRESSION_TIES) / (EPS_TENSION - EPS_COMPRESSION)
    }
}

/// Rectangular beam, tension steel only: (φMn in N·mm, net strain). The neutral axis from the equilibrium of the forces.
pub fn beam_moment(fc: f64, fy: f64, b: f64, d: f64, as_: f64) -> (f64, f64) {
    let c = as_ * fy / (0.85 * fc * beta1(fc) * b);
    let et = EPS_CU * (d - c) / c.max(1e-9);
    let mn = as_ * fy * (d - beta1(fc) * c / 2.0);
    (phi_of(et) * mn, et)
}

/// 11.3.1.1 and 11.5.6.2: φVn of a rectangular beam with stirrups (N).
pub fn beam_shear(fc: f64, fyt: f64, b: f64, d: f64, av: f64, s: f64) -> f64 {
    PHI_SHEAR * (fc.sqrt() / 6.0 * b * d + av * fyt * d / s)
}

/// 11.5.5.3: smallest Av/s (mm²/mm).
pub fn av_s_min(fc: f64, fyt: f64, b: f64) -> f64 {
    (fc.sqrt() / 16.0 * b).max(0.33 * b) / fyt
}

/// 10.5.1: smallest tension steel (mm²).
pub fn as_min(fc: f64, fy: f64, b: f64, d: f64) -> f64 {
    (fc.sqrt() / (4.0 * fy)).max(1.4 / fy) * b * d
}

/// 10.3.6.2: φPn,max of a tied column (N).
pub fn column_pmax(fc: f64, fy: f64, ag: f64, ast: f64) -> f64 {
    0.80 * PHI_COMPRESSION_TIES * (0.85 * fc * (ag - ast) + fy * ast)
}

/// Strain compatibility of a rectangular section bending about one axis, by scanning the depth of the neutral axis.
/// `bars` are the positions of the bars along the depth axis from the centroid (mm, compression side positive), `ab` one bar's
/// area, `h` the depth and `w` the width. Returns for each c: (Pn, Mn about the centroid, εt of the extreme tension bar).
pub fn scan(fc: f64, fy: f64, h: f64, w: f64, bars: &[f64], ab: f64) -> Vec<(f64, f64, f64)> {
    let top = h / 2.0;
    let b1 = beta1(fc);
    let mut out = Vec::new();
    let n = 400;
    for i in 1..=n {
        // from a small neutral axis to far beyond the section (pure compression)
        let c = h * 0.02 + h * 2.5 * (i as f64 / n as f64).powi(2);
        let a = (b1 * c).min(h);
        let mut p = 0.85 * fc * a * w;
        let mut m = 0.85 * fc * a * w * (top - a / 2.0);
        let mut et: f64 = 0.0;
        for &y in bars {
            let d = top - y; // distance from the compression face
            let eps = EPS_CU * (c - d) / c; // compression positive
            et = et.max(-eps);
            let f = (eps * ES).clamp(-fy, fy);
            // the concrete the bar displaces
            let f = if d <= a { f - 0.85 * fc } else { f };
            p += f * ab;
            m += f * ab * y;
        }
        out.push((p, m, et));
    }
    out
}

/// φMn (N·mm) at the axial load `pu` (N, compression positive) from a [`scan`], interpolated on φPn; `None` if `pu` is out of range.
pub fn moment_at(scan: &[(f64, f64, f64)], pu: f64) -> Option<f64> {
    // the capacities along the scan: φPn falls as c falls
    let pts: Vec<(f64, f64)> = scan.iter().map(|&(p, m, et)| (phi_of(et) * p, phi_of(et) * m)).collect();
    for w in pts.windows(2) {
        let ((p0, m0), (p1, m1)) = (w[0], w[1]);
        if (p0 - pu) * (p1 - pu) <= 0.0 && (p1 - p0).abs() > 1e-9 {
            let t = (pu - p0) / (p1 - p0);
            return Some(m0 + t * (m1 - m0));
        }
    }
    None
}
