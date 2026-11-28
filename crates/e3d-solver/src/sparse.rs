//! Sparse symmetric solvers, not in Gambas: compared with the band solver
//! by `e3d solvers`.
//!
//! * [`SymSparse`]: assembly storage, upper triangle by rows.
//! * [`Ldl`]: sparse LDLᵀ (up-looking, elimination tree; T. Davis, "LDL",
//!   ACM TOMS 2005). Fill depends on the node order: see [`min_degree`].
//! * [`Cg`]: preconditioned conjugate gradients with node-block Jacobi.
//!
//! The penalty supports of Gambas (diagonal x 1e200) are kept: LDLᵀ is
//! unaffected and the block preconditioner scales them away for CG.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

/// Upper triangle (j >= i) by rows; rows unsorted while assembling.
#[derive(Debug, Clone)]
pub struct SymSparse {
    pub n: usize,
    rows: Vec<Vec<(usize, f64)>>,
}

impl SymSparse {
    pub fn new(n: usize) -> Self {
        SymSparse { n, rows: vec![Vec::new(); n] }
    }

    pub fn get(&self, i: usize, j: usize) -> f64 {
        let (i, j) = if i <= j { (i, j) } else { (j, i) };
        self.rows[i].iter().find(|e| e.0 == j).map_or(0.0, |e| e.1)
    }

    pub fn set(&mut self, i: usize, j: usize, v: f64) {
        let (i, j) = if i <= j { (i, j) } else { (j, i) };
        match self.rows[i].iter_mut().find(|e| e.0 == j) {
            Some(e) => e.1 = v,
            None => self.rows[i].push((j, v)),
        }
    }

    /// Adds to the upper triangle only (the assembly visits both halves).
    pub fn add(&mut self, i: usize, j: usize, v: f64) {
        if j < i || v == 0.0 {
            return;
        }
        match self.rows[i].iter_mut().find(|e| e.0 == j) {
            Some(e) => e.1 += v,
            None => self.rows[i].push((j, v)),
        }
    }

    pub fn nnz(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }

    /// y = A x
    pub fn mul(&self, x: &[f64], y: &mut [f64]) {
        y.iter_mut().for_each(|v| *v = 0.0);
        for (i, row) in self.rows.iter().enumerate() {
            let xi = x[i];
            let mut s = 0.0;
            for &(j, v) in row {
                if j == i {
                    s += v * xi;
                } else {
                    s += v * x[j];
                    y[j] += v * xi;
                }
            }
            y[i] += s;
        }
    }

    /// Columns of the upper triangle: for each k, (i, A[i][k]) with i <= k.
    fn columns(&self) -> Vec<Vec<(usize, f64)>> {
        let mut cols = vec![Vec::new(); self.n];
        for (i, row) in self.rows.iter().enumerate() {
            for &(j, v) in row {
                cols[j].push((i, v));
            }
        }
        cols
    }
}

/// A = L D Lᵀ, L unit lower triangular stored by columns.
#[derive(Debug, Clone)]
pub struct Ldl {
    n: usize,
    lp: Vec<usize>,
    li: Vec<usize>,
    lx: Vec<f64>,
    d: Vec<f64>,
}

impl Ldl {
    /// Err(k): zero pivot at equation k.
    pub fn factor(a: &SymSparse) -> Result<Ldl, usize> {
        let n = a.n;
        let cols = a.columns();
        // symbolic: elimination tree and column counts
        const NONE: usize = usize::MAX;
        let mut parent = vec![NONE; n];
        let mut flag = vec![NONE; n];
        let mut lnz = vec![0usize; n];
        for k in 0..n {
            flag[k] = k;
            for &(mut i, _) in &cols[k] {
                while i < k && flag[i] != k {
                    if parent[i] == NONE {
                        parent[i] = k;
                    }
                    lnz[i] += 1;
                    flag[i] = k;
                    i = parent[i];
                }
            }
        }
        let mut lp = vec![0usize; n + 1];
        for k in 0..n {
            lp[k + 1] = lp[k] + lnz[k];
        }
        let total = lp[n];
        let (mut li, mut lx) = (vec![0usize; total], vec![0.0; total]);
        let mut d = vec![0.0; n];
        // numeric
        let mut y = vec![0.0; n];
        let mut pattern = vec![0usize; n];
        lnz.iter_mut().for_each(|c| *c = 0);
        for k in 0..n {
            let mut top = n;
            flag[k] = k;
            for &(i0, v) in &cols[k] {
                y[i0] += v;
                let mut len = 0;
                let mut i = i0;
                while i < k && flag[i] != k {
                    pattern[len] = i;
                    len += 1;
                    flag[i] = k;
                    i = parent[i];
                }
                while len > 0 {
                    top -= 1;
                    len -= 1;
                    pattern[top] = pattern[len];
                }
            }
            d[k] = y[k];
            y[k] = 0.0;
            for &i in &pattern[top..n] {
                let yi = y[i];
                y[i] = 0.0;
                let (p0, p1) = (lp[i], lp[i] + lnz[i]);
                for p in p0..p1 {
                    y[li[p]] -= lx[p] * yi;
                }
                let l_ki = yi / d[i];
                d[k] -= l_ki * yi;
                li[p1] = k;
                lx[p1] = l_ki;
                lnz[i] += 1;
            }
            if d[k] == 0.0 {
                return Err(k);
            }
        }
        Ok(Ldl { n, lp, li, lx, d })
    }

    pub fn nnz(&self) -> usize {
        self.lp[self.n]
    }

    /// Solves in place.
    pub fn solve(&self, x: &mut [f64]) {
        for j in 0..self.n {
            let xj = x[j];
            for p in self.lp[j]..self.lp[j + 1] {
                x[self.li[p]] -= self.lx[p] * xj;
            }
        }
        for j in 0..self.n {
            x[j] /= self.d[j];
        }
        for j in (0..self.n).rev() {
            let mut s = x[j];
            for p in self.lp[j]..self.lp[j + 1] {
                s -= self.lx[p] * x[self.li[p]];
            }
            x[j] = s;
        }
    }
}

/// Conjugate gradients preconditioned with the inverse of each node's
/// gr x gr diagonal block.
#[derive(Debug, Clone)]
pub struct Cg {
    a: SymSparse,
    gr: usize,
    /// inverse blocks, gr*gr per node
    inv: Vec<f64>,
    pub tolerance: f64,
    pub max_iter: usize,
}

/// Outcome of one CG solve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CgInfo {
    pub iterations: usize,
    /// ‖b - A x‖ / ‖b‖ (true residual, not the recurrence)
    pub residual: f64,
    pub converged: bool,
}

impl Cg {
    /// Err(row) when a diagonal block is singular.
    pub fn new(a: SymSparse, gr: usize) -> Result<Cg, usize> {
        let nn = a.n / gr;
        let mut inv = vec![0.0; nn * gr * gr];
        for b in 0..nn {
            let mut m = vec![0.0; gr * gr];
            for r in 0..gr {
                for c in 0..gr {
                    m[r * gr + c] = a.get(b * gr + r, b * gr + c);
                }
            }
            let iv = invert(&m, gr).ok_or(b * gr)?;
            inv[b * gr * gr..(b + 1) * gr * gr].copy_from_slice(&iv);
        }
        let n = a.n;
        Ok(Cg { a, gr, inv, tolerance: 1e-12, max_iter: (10 * n).max(1000) })
    }

    pub fn matrix(&self) -> &SymSparse {
        &self.a
    }

    pub fn matrix_terms(&self) -> usize {
        self.a.nnz()
    }

    fn precond(&self, r: &[f64], z: &mut [f64]) {
        let g = self.gr;
        for b in 0..r.len() / g {
            let m = &self.inv[b * g * g..(b + 1) * g * g];
            for i in 0..g {
                z[b * g + i] = (0..g).map(|j| m[i * g + j] * r[b * g + j]).sum();
            }
        }
    }

    pub fn solve(&self, b: &[f64], x: &mut [f64]) -> CgInfo {
        let n = b.len();
        let dot = |u: &[f64], v: &[f64]| u.iter().zip(v).map(|(a, b)| a * b).sum::<f64>();
        let bnorm = dot(b, b).sqrt();
        x.iter_mut().for_each(|v| *v = 0.0);
        if bnorm == 0.0 {
            return CgInfo { iterations: 0, residual: 0.0, converged: true };
        }
        let mut r = b.to_vec();
        let mut z = vec![0.0; n];
        self.precond(&r, &mut z);
        let mut p = z.clone();
        let mut q = vec![0.0; n];
        let mut rz = dot(&r, &z);
        let rz0 = rz;
        let mut it = 0;
        while it < self.max_iter {
            if rz <= 0.0 || (rz / rz0).sqrt() < self.tolerance {
                break;
            }
            self.a.mul(&p, &mut q);
            let alpha = rz / dot(&p, &q);
            for i in 0..n {
                x[i] += alpha * p[i];
                r[i] -= alpha * q[i];
            }
            self.precond(&r, &mut z);
            let rz1 = dot(&r, &z);
            let beta = rz1 / rz;
            rz = rz1;
            for i in 0..n {
                p[i] = z[i] + beta * p[i];
            }
            it += 1;
        }
        self.a.mul(x, &mut q);
        let res = b.iter().zip(&q).map(|(b, q)| (b - q) * (b - q)).sum::<f64>().sqrt() / bnorm;
        CgInfo { iterations: it, residual: res, converged: it < self.max_iter }
    }
}

/// Gauss-Jordan with partial pivoting.
fn invert(m: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut a = m.to_vec();
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    for c in 0..n {
        let p = (c..n).max_by(|&x, &y| a[x * n + c].abs().total_cmp(&a[y * n + c].abs()))?;
        if a[p * n + c] == 0.0 {
            return None;
        }
        if p != c {
            for k in 0..n {
                a.swap(p * n + k, c * n + k);
                inv.swap(p * n + k, c * n + k);
            }
        }
        let d = a[c * n + c];
        for k in 0..n {
            a[c * n + k] /= d;
            inv[c * n + k] /= d;
        }
        for r in 0..n {
            if r != c {
                let f = a[r * n + c];
                if f != 0.0 {
                    for k in 0..n {
                        a[r * n + k] -= f * a[c * n + k];
                        inv[r * n + k] -= f * inv[c * n + k];
                    }
                }
            }
        }
    }
    Some(inv)
}

/// Minimum degree order of a graph (node adjacency), on the explicit
/// elimination graph. Returns `pos[node]` = position.
pub fn min_degree(adj: &[Vec<usize>]) -> Vec<usize> {
    let n = adj.len();
    let mut g: Vec<HashSet<usize>> = adj.iter().enumerate().map(|(i, v)| v.iter().copied().filter(|&j| j != i).collect()).collect();
    let mut done = vec![false; n];
    let mut heap: BinaryHeap<Reverse<(usize, usize)>> = (0..n).map(|i| Reverse((g[i].len(), i))).collect();
    let mut pos = vec![0; n];
    let mut next = 0;
    while let Some(Reverse((deg, v))) = heap.pop() {
        if done[v] || deg != g[v].len() {
            continue;
        }
        done[v] = true;
        pos[v] = next;
        next += 1;
        let nb: Vec<usize> = g[v].drain().collect();
        for &a in &nb {
            g[a].remove(&v);
        }
        // neighbours become a clique
        for &a in &nb {
            for &b in &nb {
                if a != b {
                    g[a].insert(b);
                }
            }
        }
        for &a in &nb {
            heap.push(Reverse((g[a].len(), a)));
        }
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laplace(n: usize) -> SymSparse {
        // 1D Laplacian + identity, SPD
        let mut a = SymSparse::new(n);
        for i in 0..n {
            a.add(i, i, 3.0);
            if i + 1 < n {
                a.add(i, i + 1, -1.0);
            }
        }
        a
    }

    #[test]
    fn ldl_and_cg_solve() {
        let a = laplace(50);
        let x0: Vec<f64> = (0..50).map(|i| (i as f64).sin()).collect();
        let mut b = vec![0.0; 50];
        a.mul(&x0, &mut b);
        let f = Ldl::factor(&a).unwrap();
        let mut x = b.clone();
        f.solve(&mut x);
        assert!(x.iter().zip(&x0).all(|(a, b)| (a - b).abs() < 1e-12));
        let cg = Cg::new(a, 2).unwrap();
        let mut y = vec![0.0; 50];
        let info = cg.solve(&b, &mut y);
        assert!(info.converged && info.residual < 1e-11, "{info:?}");
        assert!(y.iter().zip(&x0).all(|(a, b)| (a - b).abs() < 1e-9));
    }

    #[test]
    fn min_degree_is_a_permutation() {
        let adj: Vec<Vec<usize>> = (0..20usize).map(|i| [i.wrapping_sub(1), i + 1].into_iter().filter(|&j| j < 20).collect()).collect();
        let mut p = min_degree(&adj);
        p.sort_unstable();
        assert_eq!(p, (0..20).collect::<Vec<_>>());
    }
}
