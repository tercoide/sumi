//! 4-node flat shell element, not in Gambas: MITC4 plate bending
//! (Reissner–Mindlin with assumed covariant transverse shear strains, Bathe
//! & Dvorkin 1985, free of shear locking for thin slabs) + bilinear membrane
//! + a small drilling stiffness, 6 dof per node like the space frame.
//!
//! Local axes: x along the side 1–2 (mean of 1–2 and 4–3), z the normal
//! (nodes counter-clockwise seen from +z), y = z × x. Rotations are right
//! handed about the local axes; the rotations of the normal are
//! βx = θy, βy = −θx.
//!
//! Resultants (per unit width, local axes): mx, my, mxy with the plate
//! convention mx = D (∂βx/∂x + ν ∂βy/∂y); for a slab with z up, a sagging
//! slab has mx < 0 (bottom in tension). [`resultants`] returns them with
//! the estru3D sign: positive = bottom in tension.

pub type V3 = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShellProps {
    pub e: f64,
    pub nu: f64,
    pub t: f64,
}

/// Local frame of a (possibly warped) quad: rows e1, e2, n; local 2D
/// coordinates of the 4 nodes (projected on the mean plane); centroid.
pub fn local_frame(p: &[V3; 4]) -> ([V3; 3], [[f64; 2]; 4], V3) {
    let c = [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k] + p[3][k]) / 4.0);
    let d1 = sub(p[2], p[0]);
    let d2 = sub(p[3], p[1]);
    let n = unit(cross(d1, d2));
    // x: mean direction of sides 1-2 and 4-3, made normal to n
    let r = add(sub(p[1], p[0]), sub(p[2], p[3]));
    let r = sub(r, scale(n, dot(r, n)));
    let e1 = unit(r);
    let e2 = cross(n, e1);
    let xy = p.map(|q| {
        let v = sub(q, c);
        [dot(v, e1), dot(v, e2)]
    });
    ([e1, e2, n], xy, c)
}

const G: f64 = 0.577_350_269_189_625_8; // 1/√3
const NAT: [[f64; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

fn shape(r: f64, s: f64) -> ([f64; 4], [f64; 4], [f64; 4]) {
    let mut n = [0.0; 4];
    let mut nr = [0.0; 4];
    let mut ns = [0.0; 4];
    for i in 0..4 {
        let (ri, si) = (NAT[i][0], NAT[i][1]);
        n[i] = 0.25 * (1.0 + r * ri) * (1.0 + s * si);
        nr[i] = 0.25 * ri * (1.0 + s * si);
        ns[i] = 0.25 * si * (1.0 + r * ri);
    }
    (n, nr, ns)
}

/// Jacobian [[x_r, y_r], [x_s, y_s]], its determinant and the Cartesian
/// derivatives of the shape functions.
fn jac(xy: &[[f64; 2]; 4], r: f64, s: f64) -> ([[f64; 2]; 2], f64, [f64; 4], [f64; 4], [f64; 4]) {
    let (n, nr, ns) = shape(r, s);
    let mut j = [[0.0; 2]; 2];
    for i in 0..4 {
        j[0][0] += nr[i] * xy[i][0];
        j[0][1] += nr[i] * xy[i][1];
        j[1][0] += ns[i] * xy[i][0];
        j[1][1] += ns[i] * xy[i][1];
    }
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let mut nx = [0.0; 4];
    let mut ny = [0.0; 4];
    for i in 0..4 {
        nx[i] = (j[1][1] * nr[i] - j[0][1] * ns[i]) / det;
        ny[i] = (-j[1][0] * nr[i] + j[0][0] * ns[i]) / det;
    }
    (j, det, n, nx, ny)
}

/// Local dof index: node i, component c (u v w θx θy θz).
fn ix(i: usize, c: usize) -> usize {
    6 * i + c
}

/// Covariant transverse shear γ_rz or γ_sz at (r, s) as a row on the 24 dofs.
fn covariant_shear(xy: &[[f64; 2]; 4], r: f64, s: f64, along_r: bool) -> [f64; 24] {
    let (n, nr, ns) = shape(r, s);
    let (mut xr, mut yr) = (0.0, 0.0);
    for i in 0..4 {
        let d = if along_r { nr[i] } else { ns[i] };
        xr += d * xy[i][0];
        yr += d * xy[i][1];
    }
    let mut row = [0.0; 24];
    for i in 0..4 {
        let d = if along_r { nr[i] } else { ns[i] };
        row[ix(i, 2)] += d; // ∂w/∂r
        row[ix(i, 4)] += n[i] * xr; // βx = θy
        row[ix(i, 3)] -= n[i] * yr; // βy = −θx
    }
    row
}

/// Bending and shear B matrices (local, 24 dofs) at (r, s).
fn b_plate(xy: &[[f64; 2]; 4], r: f64, s: f64) -> ([[f64; 24]; 3], [[f64; 24]; 2], f64) {
    let (j, det, _n, nx, ny) = jac(xy, r, s);
    let mut bb = [[0.0; 24]; 3];
    for i in 0..4 {
        bb[0][ix(i, 4)] = nx[i]; // ∂βx/∂x
        bb[1][ix(i, 3)] = -ny[i]; // ∂βy/∂y
        bb[2][ix(i, 4)] = ny[i]; // ∂βx/∂y + ∂βy/∂x
        bb[2][ix(i, 3)] = -nx[i];
    }
    // MITC4 tying: γ_rz at (0, ∓1), γ_sz at (∓1, 0)
    let (rb, rd) = (covariant_shear(xy, 0.0, -1.0, true), covariant_shear(xy, 0.0, 1.0, true));
    let (sa, sc) = (covariant_shear(xy, -1.0, 0.0, false), covariant_shear(xy, 1.0, 0.0, false));
    let mut grs = [[0.0; 24]; 2];
    for k in 0..24 {
        grs[0][k] = 0.5 * (1.0 - s) * rb[k] + 0.5 * (1.0 + s) * rd[k];
        grs[1][k] = 0.5 * (1.0 - r) * sa[k] + 0.5 * (1.0 + r) * sc[k];
    }
    // [γr, γs] = J [γx, γy]  ->  [γx, γy] = J⁻¹ [γr, γs]
    let inv = [[j[1][1] / det, -j[0][1] / det], [-j[1][0] / det, j[0][0] / det]];
    let mut bs = [[0.0; 24]; 2];
    for k in 0..24 {
        bs[0][k] = inv[0][0] * grs[0][k] + inv[0][1] * grs[1][k];
        bs[1][k] = inv[1][0] * grs[0][k] + inv[1][1] * grs[1][k];
    }
    (bb, bs, det)
}

fn b_membrane(xy: &[[f64; 2]; 4], r: f64, s: f64) -> ([[f64; 24]; 3], f64) {
    let (_, det, _, nx, ny) = jac(xy, r, s);
    let mut bm = [[0.0; 24]; 3];
    for i in 0..4 {
        bm[0][ix(i, 0)] = nx[i];
        bm[1][ix(i, 1)] = ny[i];
        bm[2][ix(i, 0)] = ny[i];
        bm[2][ix(i, 1)] = nx[i];
    }
    (bm, det)
}

fn d_bending(pr: &ShellProps) -> [[f64; 3]; 3] {
    let d = pr.e * pr.t.powi(3) / (12.0 * (1.0 - pr.nu * pr.nu));
    [[d, d * pr.nu, 0.0], [d * pr.nu, d, 0.0], [0.0, 0.0, d * (1.0 - pr.nu) / 2.0]]
}

fn d_membrane(pr: &ShellProps) -> [[f64; 3]; 3] {
    let d = pr.e * pr.t / (1.0 - pr.nu * pr.nu);
    [[d, d * pr.nu, 0.0], [d * pr.nu, d, 0.0], [0.0, 0.0, d * (1.0 - pr.nu) / 2.0]]
}

fn shear_modulus_t(pr: &ShellProps) -> f64 {
    5.0 / 6.0 * pr.e / (2.0 * (1.0 + pr.nu)) * pr.t
}

/// Adds Bᵀ D B w to k.
fn add_btdb<const R: usize>(k: &mut [[f64; 24]; 24], b: &[[f64; 24]; R], d: &[[f64; R]; R], w: f64) {
    let mut db = [[0.0; 24]; R];
    for i in 0..R {
        for c in 0..24 {
            db[i][c] = (0..R).map(|j| d[i][j] * b[j][c]).sum();
        }
    }
    for a in 0..24 {
        for c in 0..24 {
            let mut v = 0.0;
            for i in 0..R {
                v += b[i][a] * db[i][c];
            }
            k[a][c] += v * w;
        }
    }
}

/// Local 24 x 24 stiffness.
pub fn local_stiffness(xy: &[[f64; 2]; 4], pr: &ShellProps) -> [[f64; 24]; 24] {
    let mut k = [[0.0; 24]; 24];
    let (db, dm) = (d_bending(pr), d_membrane(pr));
    let gs = shear_modulus_t(pr);
    let ds = [[gs, 0.0], [0.0, gs]];
    for &r in &[-G, G] {
        for &s in &[-G, G] {
            let (bb, bs, det) = b_plate(xy, r, s);
            add_btdb(&mut k, &bb, &db, det);
            add_btdb(&mut k, &bs, &ds, det);
            let (bm, det) = b_membrane(xy, r, s);
            add_btdb(&mut k, &bm, &dm, det);
        }
    }
    // drilling: a small spring on θz (1/1000 of the bending rotation stiffness)
    let kr = (0..4).map(|i| k[ix(i, 3)][ix(i, 3)].max(k[ix(i, 4)][ix(i, 4)])).fold(0.0, f64::max);
    for i in 0..4 {
        k[ix(i, 5)][ix(i, 5)] += 1e-3 * kr;
    }
    k
}

/// Global 24 x 24 stiffness of the element with corner coordinates `p`.
pub fn stiffness(p: &[V3; 4], pr: &ShellProps) -> Vec<f64> {
    let (rot, xy, _) = local_frame(p);
    let kl = local_stiffness(&xy, pr);
    // K = Tᵀ K_l T, T = blockdiag(rot) (rows e1, e2, n map global -> local)
    let mut kt = vec![0.0; 24 * 24]; // K_l T
    for a in 0..24 {
        for bnode in 0..8 {
            for c in 0..3 {
                let mut v = 0.0;
                for m in 0..3 {
                    v += kl[a][3 * bnode + m] * rot[m][c];
                }
                kt[a * 24 + 3 * bnode + c] = v;
            }
        }
    }
    let mut kg = vec![0.0; 24 * 24];
    for anode in 0..8 {
        for c in 0..3 {
            for b in 0..24 {
                let mut v = 0.0;
                for m in 0..3 {
                    v += rot[m][c] * kt[(3 * anode + m) * 24 + b];
                }
                kg[(3 * anode + c) * 24 + b] = v;
            }
        }
    }
    kg
}

/// Equivalent nodal forces (global, 24) of a uniform area load `q`
/// (global force per area): ∫ N_i q dA.
pub fn area_load(p: &[V3; 4], q: V3) -> [f64; 24] {
    let (_, xy, _) = local_frame(p);
    let mut f = [0.0; 24];
    for &r in &[-G, G] {
        for &s in &[-G, G] {
            let (_, det, n, _, _) = jac(&xy, r, s);
            for i in 0..4 {
                for c in 0..3 {
                    f[6 * i + c] += n[i] * q[c] * det;
                }
            }
        }
    }
    f
}

/// Area of the element.
pub fn area(p: &[V3; 4]) -> f64 {
    let (_, xy, _) = local_frame(p);
    let mut a = 0.0;
    for &r in &[-G, G] {
        for &s in &[-G, G] {
            a += jac(&xy, r, s).1;
        }
    }
    a
}

/// Resultants at the centre: [mx, my, mxy, qx, qy] in local axes, moments
/// positive with the bottom (−z) in tension. `d` = global displacements of
/// the 4 nodes (6 each).
pub fn resultants(p: &[V3; 4], pr: &ShellProps, d: &[f64; 24]) -> [f64; 5] {
    let (rot, xy, _) = local_frame(p);
    let mut dl = [0.0; 24];
    for nb in 0..8 {
        for m in 0..3 {
            dl[3 * nb + m] = (0..3).map(|c| rot[m][c] * d[3 * nb + c]).sum();
        }
    }
    let (bb, bs, _) = b_plate(&xy, 0.0, 0.0);
    let db = d_bending(pr);
    let kap: Vec<f64> = (0..3).map(|i| (0..24).map(|k| bb[i][k] * dl[k]).sum()).collect();
    let m: Vec<f64> = (0..3).map(|i| (0..3).map(|j| db[i][j] * kap[j]).sum()).collect();
    let gs = shear_modulus_t(pr);
    let q: Vec<f64> = (0..2).map(|i| gs * (0..24).map(|k| bs[i][k] * dl[k]).sum::<f64>()).collect();
    [-m[0], -m[1], -m[2], q[0], q[1]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(u: V3, v: V3) -> V3 {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq() -> [V3; 4] {
        [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, -1.5], [0.0, 0.0, -1.5]]
    }

    #[test]
    fn symmetric_and_rigid_body_modes() {
        let pr = ShellProps { e: 1e7, nu: 0.2, t: 0.1 };
        let p = sq();
        let k = stiffness(&p, &pr);
        for a in 0..24 {
            for b in 0..24 {
                assert!((k[a * 24 + b] - k[b * 24 + a]).abs() < 1e-6 * (1.0 + k[a * 24 + a].abs()));
            }
        }
        // translations and rotations of the whole element produce no forces
        let rigid = |f: &dyn Fn(V3) -> ([f64; 3], [f64; 3])| {
            let mut d = [0.0; 24];
            for i in 0..4 {
                let (u, r) = f(p[i]);
                d[6 * i..6 * i + 3].copy_from_slice(&u);
                d[6 * i + 3..6 * i + 6].copy_from_slice(&r);
            }
            let scale = k.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            for a in 0..24 {
                let fa: f64 = (0..24).map(|b| k[a * 24 + b] * d[b]).sum();
                assert!(fa.abs() < 1e-8 * scale, "dof {a}: {fa}");
            }
        };
        rigid(&|_| ([1.0, 0.0, 0.0], [0.0; 3]));
        rigid(&|_| ([0.0, 1.0, 0.0], [0.0; 3]));
        rigid(&|_| ([0.0, 0.0, 1.0], [0.0; 3]));
        // rotation about global x: u = θ × r with θ = (1,0,0) (out of plane for this xz element)
        rigid(&|q| (cross([1.0, 0.0, 0.0], q), [1.0, 0.0, 0.0]));
        rigid(&|q| (cross([0.0, 0.0, 1.0], q), [0.0, 0.0, 1.0]));
    }

    #[test]
    fn load_sums_to_total() {
        let f = area_load(&sq(), [0.0, -2.0, 0.0]);
        let total: f64 = (0..4).map(|i| f[6 * i + 1]).sum();
        assert!((total + 2.0 * 3.0).abs() < 1e-12);
        assert!((area(&sq()) - 3.0).abs() < 1e-12);
    }
}
