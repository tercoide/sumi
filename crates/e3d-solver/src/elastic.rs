//! Deflected shape ("elástica") of the bars: port of `clc.generar_elastica`
//! and the `Elastica*` formulas, plus the local -> global placement done by
//! `grf` when drawing (`SetLocalMatrix` / `Local3D`).
//!
//! `GenElaBar` / `GenElaGlo` are not ported: they are not called and would not
//! run (they index `e3d.EsfExtBar[bar]`, which no longer exists).

use crate::gpow::*;
use crate::{q_local, Load, PBar, Prepared, StateResult, M12};

/// `clc.ElasticaMom`: deflection of a simply supported beam with end moments.
fn elastica_mom(ma: f64, mb: f64, l: f64, x: f64, e: f64, i: f64) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    ((ma * p2(x) / 2.0 - ma * p3(x) / 6.0 / l - ma * l * x / 3.0) + (mb * p3(x) / 6.0 / l - mb * l * x / 6.0)) / e / i
}

/// `clc.ElasticaPun`: point load p at a.
fn elastica_pun(p: f64, l: f64, a: f64, x: f64, e: f64, i: f64) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    let b = l - a;
    if x <= a {
        -p / e / i * (b * p3(x) / 6.0 / l + (p2(a) / 2.0 - a * l / 3.0 - p3(a) / l / 6.0) * x)
    } else {
        -p / e / i * (a * p2(x) / 2.0 - a * p3(x) / l / 6.0 - a * l * x / 3.0 - p3(a) / l * x / 6.0 + p3(a) / 6.0)
    }
}

/// `clc.ElasticaRep`: uniform load q.
fn elastica_rep(q: f64, l: f64, x: f64, e: f64, i: f64) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    -q / 2.0 / e / i * (p3(x) * l / 6.0 - p4(x) / 12.0 - p3(l) * x / 12.0)
}

/// `clc.ElasticaRepParc` (approximation by a point + a uniform load, as Gambas).
fn elastica_rep_parc(q: f64, l: f64, a: f64, c: f64, x: f64, e: f64, i: f64) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    elastica_pun(q * (1.0 - c / l) * c, l, a + c / 2.0, x, e, i) + elastica_rep(q * c * c / l / l, l, x, e, i)
}

/// `clc.ElasticaTem`: px = t top, py = t bottom, a = height, b = coefficient.
fn elastica_tem(px: f64, py: f64, l: f64, a: f64, b: f64, x: f64, e: f64, i: f64) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    let dt = py - px;
    b * dt / a * (p2(x) / 2.0 - l * x / 2.0)
}

/// `clc.ElasticaTriangInv`. Gambas has `84 / 4320 * x`, missing `l^3`
/// (dimensionally wrong); fixed mode uses `84 / 4320 * l^3 * x` (F6), the
/// textbook q x (7 l^4 - 10 l² x² + 3 x^4) / (360 l EI).
fn elastica_triang_inv(q: f64, l: f64, x: f64, e: f64, i: f64, compat: bool) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    let last = if compat { 84.0 / 4320.0 * x } else { 84.0 / 4320.0 * p3(l) * x };
    q / e / i * (pw(x, 5.0) / 120.0 / l - l * p3(x) / 36.0 + last)
}

/// `clc.ElasticaTriang`
fn elastica_triang(q: f64, l: f64, x: f64, e: f64, i: f64, compat: bool) -> f64 {
    if e == 0.0 || i == 0.0 {
        return 0.0;
    }
    elastica_triang_inv(q, l, l - x, e, i, compat)
}

/// Local deflection of one load at x: (ey, ez).
fn load_deflection(b: &PBar, c: &Load, rot: &M12, gr: usize, x: f64, compat: bool) -> (f64, f64) {
    let (l, e, iy, iz) = (b.l, b.e, b.iy, b.iz);
    match c.kind {
        21 => {
            let (_, py, pz) = q_local(rot, gr, c.px, c.py, c.pz);
            (elastica_pun(py, l, c.a, x, e, iz), elastica_pun(pz, l, c.a, x, e, iy))
        }
        22 => {
            let (_, py, pz) = q_local(rot, gr, c.px, c.py, c.pz);
            let ez = if compat {
                elastica_pun(pz, l, c.a, x, e, iy) // sic: point formula for a uniform load
            } else {
                elastica_rep(pz, l, x, e, iy) // F5
            };
            (elastica_rep(py, l, x, e, iz), ez)
        }
        1 => (elastica_pun(c.py, l, c.a, x, e, iz), elastica_pun(c.pz, l, c.a, x, e, iy)),
        2 => (elastica_rep(c.py, l, x, e, iz), elastica_rep(c.pz, l, x, e, iy)),
        3 => (elastica_rep_parc(c.py, l, c.a, c.b, x, e, iz), elastica_rep_parc(c.pz, l, c.a, c.b, x, e, iy)),
        4 => (elastica_tem(c.px, c.py, l, c.a, c.b, x, e, iz), 0.0),
        5 => (elastica_triang(c.py, l, x, e, iz, compat), elastica_triang(c.pz, l, x, e, iy, compat)),
        6 => (elastica_triang_inv(c.py, l, x, e, iz, compat), elastica_triang_inv(c.pz, l, x, e, iy, compat)),
        _ => (0.0, 0.0),
    }
}

/// `clc.generar_elastica` -> `model.vectorE`: `points + 1` local points
/// (x, ey, ez) from the start node (index 0) to the end node (index
/// `points`), relative to the straight line between the *displaced* ends.
/// Gambas uses `setting.IntervaloElastica` = 20. Empty if `points <= 2`
/// (Gambas leaves the previous vector).
pub fn elastic_curve(p: &Prepared, r: &StateResult, bar: usize, points: usize) -> Vec<[f64; 3]> {
    if points <= 2 {
        return Vec::new();
    }
    let b = &p.bars[bar];
    let ef = &r.end_forces[bar];
    let (l, e, iy, iz) = (b.l, b.e, b.iy, b.iz);
    let (rot, _) = crate::gen_mat_rot(b, p.kind, p.gr);
    let n = points as f64;
    // Gambas stores x = a * l / (points + 1) while evaluating at a * l / points
    let paso_x = if p.compat { l / (n + 1.0) } else { l / n };

    let mut v = vec![[0.0; 3]; points + 1];
    v[points] = [l, 0.0, 0.0];
    for (a, pt) in v.iter_mut().enumerate().take(points).skip(1) {
        let x = a as f64 * l / n;
        let ey = elastica_mom(ef.ni[5], ef.nf[5], l, x, e, iz);
        let ez = -elastica_mom(ef.ni[4], ef.nf[4], l, x, e, iy);
        *pt = [paso_x * a as f64, ey, ez];
    }
    for c in b.loads.iter().filter(|c| c.state == r.state) {
        for (a, pt) in v.iter_mut().enumerate().take(points).skip(1) {
            let (ey, ez) = load_deflection(b, c, &rot, p.gr, a as f64 * l / n, p.compat);
            pt[1] += ey;
            pt[2] += ez;
        }
    }
    v
}

/// Deflected bar in global coordinates, as `grf` draws it: displaced ends
/// (scaled by `factor`, Gambas `FactorFlecha`) joined by a straight line plus
/// the scaled local deflection.
///
/// Gambas `Local3D` multiplies by the global->local matrix instead of its
/// transpose, mirroring the deflection of inclined and vertical bars; fixed
/// mode uses the transpose (F8).
pub fn deflected_polyline(p: &Prepared, r: &StateResult, bar: usize, points: usize, factor: f64) -> Vec<[f64; 3]> {
    let b = &p.bars[bar];
    let (ni, nf) = (&p.nodes[b.ni], &p.nodes[b.nf]);
    let (di, df) = (r.displacements[b.ni], r.displacements[b.nf]);
    let start = [ni.x + factor * di[0], ni.y + factor * di[1], ni.z + factor * di[2]];
    let end = [nf.x + factor * df[0], nf.y + factor * df[1], nf.z + factor * df[2]];
    let curve = elastic_curve(p, r, bar, points);
    if curve.is_empty() {
        return vec![start, end];
    }
    let m = local_matrix([ni.x, ni.y, ni.z], [nf.x, nf.y, nf.z]);
    let n = points as f64;
    curve
        .iter()
        .enumerate()
        .map(|(t, c)| {
            let pd = [0.0, factor * c[1], factor * c[2]];
            let g = if p.compat { mat_vec(&m, &pd) } else { mat_t_vec(&m, &pd) };
            let s = t as f64 / n;
            [start[0] + (end[0] - start[0]) * s + g[0], start[1] + (end[1] - start[1]) * s + g[1], start[2] + (end[2] - start[2]) * s + g[2]]
        })
        .collect()
}

/// `grf.SetLocalMatrix` (same as the 3x3 block of `GenMatRot`).
pub fn local_matrix(v0: [f64; 3], v1: [f64; 3]) -> [[f64; 3]; 3] {
    let (lx, ly, lz) = (v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]);
    let l = (p2(lx) + p2(ly) + p2(lz)).sqrt();
    let d = (p2(lx) + p2(lz)).sqrt();
    if d != 0.0 {
        [[lx / l, ly / l, lz / l], [-ly * lx / l / d, d / l, -ly * lz / l / d], [-lz / d, 0.0, lx / d]]
    } else if ly > 0.0 {
        [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    } else {
        [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
    }
}

fn mat_vec(m: &[[f64; 3]; 3], v: &[f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn mat_t_vec(m: &[[f64; 3]; 3], v: &[f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[0][i] * v[0] + m[1][i] * v[1] + m[2][i] * v[2])
}
