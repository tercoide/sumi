//! Slabs as a grillage (estru3D) against slabs as shell finite elements on
//! the same grid: same nodes, same beams and columns, same loads
//! ([`Model::comparison_loads`]), service D + L (states 1 + 2 + 3).

use crate::{beam_chains, dot, fmt, sub, KIND_SLAB};
use e3d_core::units::UnitFactors;
use e3d_core::{fem::SlabFem, MaterialLibrary, Model};
use e3d_i18n::{t as tr, tf};
use e3d_solver::{plates, Options, Prepared, StateResult};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default)]
pub struct SlabCmp {
    pub name: String,
    /// [grillage of the file, Hambly grillage, FEM]
    pub deflection: [f64; 3],
    /// per direction x, z: span M+ and support M− (per unit width) of each model
    pub m_pos: [[f64; 3]; 2],
    pub m_neg: [[f64; 3]; 2],
}

#[derive(Debug, Clone, Default)]
pub struct BeamCmp {
    pub name: String,
    pub m_pos: [f64; 3],
    pub m_neg: [f64; 3],
    pub deflection: [f64; 3],
}

#[derive(Debug, Clone, Default)]
pub struct Comparison {
    pub conversion: Vec<SlabFem>,
    pub totals: [[f64; 3]; 3],
    pub slabs: Vec<SlabCmp>,
    pub beams: Vec<BeamCmp>,
    /// Largest difference of a support's vertical reaction against FEM,
    /// relative to the largest reaction, for each grillage.
    pub reaction_diff: [f64; 2],
    pub max_reaction: f64,
    /// Largest vertical displacement of any node.
    pub max_dy: [f64; 3],
    pub seconds: [f64; 3],
    pub equations: [usize; 3],
    /// FEM mesh: shortest element side and worst aspect ratio (long / short side).
    pub min_side: f64,
    pub worst_aspect: f64,
}

struct Solved {
    p: Prepared,
    /// states 1, 2, 3
    r: Vec<StateResult>,
}

impl Solved {
    fn dy(&self, n: usize) -> f64 {
        self.r.iter().map(|r| r.displacements[n][1]).sum()
    }
    fn section(&self, b: usize, sol: usize, k: usize) -> f64 {
        self.r.iter().map(|r| r.sections[b][sol][k]).sum()
    }
    fn plate(&self, i: usize) -> [f64; 5] {
        let mut v = [0.0; 5];
        for r in &self.r {
            for (a, b) in v.iter_mut().zip(r.plates[i]) {
                *a += b;
            }
        }
        v
    }
}

fn solve(m: &Model, lib: &MaterialLibrary, opts: &Options) -> Result<(Solved, f64), String> {
    let t0 = std::time::Instant::now();
    let p = e3d_solver::prepare(m, lib, opts).map_err(|e| e.to_string())?;
    let r: Result<Vec<_>, _> = e3d_solver::solve_all(&p, &[1, 2, 3], opts).into_iter().collect();
    let r = r.map_err(|e| e.to_string())?;
    Ok((Solved { p, r }, t0.elapsed().as_secs_f64()))
}

pub fn compare(m: &Model, lib: &MaterialLibrary, opts: &Options) -> Result<Comparison, String> {
    let f = UnitFactors::from_units(&m.units);
    let mut a = m.clone();
    a.plates.clear();
    let ta = a.comparison_loads(lib, &f, [1, 2, 3]);
    let ah = a.hambly();
    let mut b = a.clone();
    let conversion = b.mesh_slabs();
    let tb = b.comparison_loads(lib, &f, [1, 2, 3]);
    let (s0, k0) = solve(&a, lib, opts)?;
    let (s1, k1) = solve(&ah, lib, opts)?;
    let (s2, k2) = solve(&b, lib, opts)?;
    let sol = [&s0, &s1, &s2];
    let grill = [(&a, &s0), (&ah, &s1)];
    let mut c = Comparison {
        conversion,
        totals: [ta, ta, tb],
        seconds: [k0, k1, k2],
        equations: [s0.p.nodes.len() * 6, s1.p.nodes.len() * 6, s2.p.nodes.len() * 6],
        ..Default::default()
    };

    if std::env::var("ESTRU3D_DEBUG").is_ok() {
        for (si, sl) in b.slabs.iter().enumerate() {
            let pa: f64 = b.plates.iter().enumerate().filter(|(_, p)| p.slab == sl.handle).map(|(i, _)| e3d_core::fem::plate_area(&b, i)).sum();
            let sa = a.slab_area(&a.slabs[si]).unwrap_or(0.0);
            if (pa - sa).abs() > 1e-3 * sa.max(1e-9) {
                eprintln!("slab {} #{si}: plates {pa:.3} vs slab {sa:.3} ({} plates) corners {:?}", sl.name, b.plates.iter().filter(|p| p.slab == sl.handle).count(), a.slabs[si].nodes.iter().map(|h| a.node(h).map(|n| (n.x, n.y, n.z))).collect::<Vec<_>>());
            }
        }
    }
    // mesh quality
    let (mut min_side, mut worst) = (f64::MAX, 1.0f64);
    for q in &s2.p.plates {
        let c = q.coords(&s2.p);
        let sides: Vec<f64> = (0..4).map(|k| { let d = sub(c[(k + 1) % 4], c[k]); dot(d, d).sqrt() }).filter(|&l| l > 1e-9).collect();
        let (lo, hi) = sides.iter().fold((f64::MAX, 0.0f64), |a, &l| (a.0.min(l), a.1.max(l)));
        min_side = min_side.min(lo);
        if std::env::var("ESTRU3D_DEBUG").is_ok() && hi / lo > 20.0 {
            eprintln!("bad plate {} aspect {:.0} {:?}", q.handle, hi / lo, c.map(|p| p.map(|v| (v * 1000.0).round() / 1000.0)));
        }
        worst = worst.max(hi / lo);
    }
    c.min_side = if min_side == f64::MAX { 0.0 } else { min_side };
    c.worst_aspect = worst;

    // the FEM model has its own mesh: nodes are matched by handle
    let nidx: HashMap<&str, usize> = a.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
    let nidx_b: HashMap<&str, usize> = b.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
    for (k, s) in sol.iter().enumerate() {
        c.max_dy[k] = (0..s.p.nodes.len()).map(|n| s.dy(n).abs()).fold(0.0, f64::max);
    }

    // reactions, by node handle
    let react = |s: &Solved| -> HashMap<String, f64> {
        let mut h = HashMap::new();
        for r in &s.r {
            for (n, v) in &r.reactions {
                *h.entry(s.p.nodes[*n].handle.clone()).or_insert(0.0) += v[1];
            }
        }
        h
    };
    let rf = react(&s2);
    c.max_reaction = rf.values().fold(0.0f64, |x, v| x.max(v.abs()));
    for (k, s) in [&s0, &s1].into_iter().enumerate() {
        let r = react(s);
        c.reaction_diff[k] = r.iter().map(|(n, v)| (v - rf.get(n).copied().unwrap_or(0.0)).abs()).fold(0.0, f64::max) / c.max_reaction.max(1e-300);
    }

    // slabs
    let members = a.slab_members(false);
    let ends = a.bar_ends_xyz();
    let steps = s0.r[0].sections.first().map_or(25, |s| s[5].len() - 1);
    let mut plates_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, p) in b.plates.iter().enumerate() {
        plates_of.entry(p.slab.as_str()).or_default().push(i);
    }
    for (si, slab) in a.slabs.iter().enumerate() {
        let corner = |k: usize| nidx.get(slab.nodes[k].as_str()).copied();
        let (Some(i1), Some(i2), Some(i3), Some(i4)) = (corner(0), corner(1), corner(2), corner(3)) else { continue };
        let corner_b = |k: usize| nidx_b.get(slab.nodes[k].as_str()).copied();
        if members[si].is_empty() {
            continue;
        }
        let xyz = |i: usize| xyz_of(&a, i);
        let (c1, uu, ww) = (xyz(i1), sub(xyz(i2), xyz(i1)), sub(xyz(i3), xyz(i1)));
        let (a11, a12, a22) = (dot(uu, uu), dot(uu, ww), dot(ww, ww));
        let det = a11 * a22 - a12 * a12;
        let param = |q: [f64; 3]| {
            let v = sub(q, c1);
            let (bu, bw) = (dot(v, uu), dot(v, ww));
            ((a22 * bu - a12 * bw) / det, (a11 * bw - a12 * bu) / det)
        };
        let mut sc = SlabCmp { name: if slab.name.trim().is_empty() { format!("L{}", si + 1) } else { slab.name.clone() }, ..Default::default() };
        // deflection relative to the corners, at the slab's nodes in each model
        let nodes: HashSet<usize> = members[si].iter().flat_map(|&bi| [nidx.get(a.bars[bi].ni.as_str()).copied(), nidx.get(a.bars[bi].nf.as_str()).copied()]).flatten().collect();
        let nodes_b: HashSet<usize> = plates_of
            .get(slab.handle.as_str())
            .map(|v| v.iter().flat_map(|&pi| b.plates[pi].nodes.iter().filter_map(|h| nidx_b.get(h.as_str()).copied())).collect())
            .unwrap_or_default();
        for (k, s) in sol.iter().enumerate() {
            let (model, set, cs) = if k == 2 { (&b, &nodes_b, [corner_b(0), corner_b(1), corner_b(2), corner_b(3)]) } else { (&a, &nodes, [Some(i1), Some(i2), Some(i3), Some(i4)]) };
            let [Some(j1), Some(j2), Some(j3), Some(j4)] = cs else { continue };
            let (y1, y2, y3, y4) = (s.dy(j1), s.dy(j2), s.dy(j3), s.dy(j4));
            sc.deflection[k] = set
                .iter()
                .map(|&n| {
                    let (u, w) = param(xyz_of(model, n));
                    (s.dy(n) - (y1 * (1.0 - u) * (1.0 - w) + y2 * u * (1.0 - w) + y3 * (1.0 - u) * w + y4 * u * w)).abs()
                })
                .fold(0.0, f64::max);
        }
        let mut put = |k: usize, dir: usize, t: f64, mval: f64| {
            if (0.2..=0.8).contains(&t) {
                sc.m_pos[dir][k] = sc.m_pos[dir][k].max(mval);
            } else {
                sc.m_neg[dir][k] = sc.m_neg[dir][k].min(mval);
            }
        };
        // grillages: bar moment / strip width
        let frame = a.bars_in_slab(si, &members[si], &ends);
        let widths = a.tributary_widths(&frame, a.slab_normal(si));
        let width: HashMap<usize, f64> = frame.iter().copied().zip(widths).collect();
        for (k, (gm, gs)) in grill.iter().enumerate() {
            for &bi in &members[si] {
                let (Some((pa, pb)), Some(&w)) = (ends[bi], width.get(&bi)) else { continue };
                if w <= 0.0 || gm.bars[bi].kind != KIND_SLAB {
                    continue;
                }
                let d = sub(pb, pa);
                let along_x = dot(d, uu).abs() / a11.sqrt() >= dot(d, ww).abs() / a22.sqrt();
                for st in 0..=steps {
                    let q = [0, 1, 2].map(|j| pa[j] + d[j] * st as f64 / steps as f64);
                    let (tu, tw) = param(q);
                    let mv = gs.section(bi, 5, st) / (2.0 * w);
                    put(k, if along_x { 0 } else { 1 }, if along_x { tu } else { tw }, mv);
                }
            }
        }
        // plates: moments at the centre turned to the slab's directions
        let ux = uu.map(|v| v / a11.sqrt());
        let wz = ww.map(|v| v / a22.sqrt());
        for &pi in plates_of.get(slab.handle.as_str()).map(|v| v.as_slice()).unwrap_or(&[]) {
            let pp = &s2.p.plates[pi];
            let (rot, _, cen) = plates::local_frame(&pp.coords(&s2.p));
            let [mx, my, mxy, _, _] = s2.plate(pi);
            let (tu, tw) = param(cen);
            for (dir, axis, t) in [(0, ux, tu), (1, wz, tw)] {
                let (cs, sn) = (dot(rot[0], axis), dot(rot[1], axis));
                put(2, dir, t, mx * cs * cs + my * sn * sn + 2.0 * mxy * cs * sn);
            }
        }
        // round-off zeros
        for dir in 0..2 {
            for k in 0..3 {
                let tol = 1e-6 * sc.m_pos[dir][k].abs();
                if sc.m_neg[dir][k].abs() <= tol {
                    sc.m_neg[dir][k] = 0.0;
                }
            }
        }
        c.slabs.push(sc);
    }

    // beams: chains of each model (the FEM model's beams are split at the mesh)
    let ends_b = b.bar_ends_xyz();
    let chains_a = beam_chains(&a, &ends);
    let chains_b: HashMap<String, Vec<(usize, bool)>> = beam_chains(&b, &ends_b).into_iter().collect();
    for (name, chain) in chains_a {
        let mut bc = BeamCmp { name: name.clone(), ..Default::default() };
        let chain_b = chains_b.get(&name).cloned().unwrap_or_default();
        for (k, s, model, ch) in [(0, &s0, &a, &chain), (1, &s1, &a, &chain), (2, &s2, &b, &chain_b)] {
            for &(bi, _) in ch {
                for st in 0..=steps {
                    let mv = s.section(bi, 5, st);
                    bc.m_pos[k] = bc.m_pos[k].max(mv);
                    bc.m_neg[k] = bc.m_neg[k].min(mv);
                }
            }
            // deflection: largest |dy| of its nodes relative to the line between its ends
            let ix: HashMap<&str, usize> = model.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
            let nodes: Vec<usize> = ch
                .iter()
                .flat_map(|&(bi, rev)| {
                    let x = &model.bars[bi];
                    let (s_, e) = if rev { (&x.nf, &x.ni) } else { (&x.ni, &x.nf) };
                    [ix[s_.as_str()], ix[e.as_str()]]
                })
                .collect();
            if let (Some(&n0), Some(&n1)) = (nodes.first(), nodes.last()) {
                let (y0, y1) = (s.dy(n0), s.dy(n1));
                let (p0, p1) = (xyz_of(model, n0), xyz_of(model, n1));
                let l = sub(p1, p0);
                let l2 = dot(l, l).max(1e-300);
                bc.deflection[k] = nodes
                    .iter()
                    .map(|&n| {
                        let t = dot(sub(xyz_of(model, n), p0), l) / l2;
                        (s.dy(n) - (y0 + (y1 - y0) * t)).abs()
                    })
                    .fold(0.0, f64::max);
            }
        }
        c.beams.push(bc);
    }
    Ok(c)
}

fn xyz_of(m: &Model, n: usize) -> [f64; 3] {
    [m.nodes[n].x, m.nodes[n].y, m.nodes[n].z]
}

/// How much `x` differs from the reference `r`.
fn pct(r: f64, x: f64) -> String {
    if r.abs() < 1e-12 && x.abs() < 1e-12 {
        return "—".into();
    }
    if r.abs() < 1e-12 {
        return "∞".into();
    }
    format!("{:+.0}%", 100.0 * (x - r) / r.abs())
}

/// Report tables of a comparison.
pub fn tables(c: &Comparison) -> Vec<e3d_report::Table> {
    use e3d_report::Table;
    let h = |v: &[&'static str]| v.iter().map(|s| tr(s).to_string()).collect::<Vec<_>>();
    let mut out = Vec::new();
    let tri: usize = c.conversion.iter().map(|x| x.triangles).sum();
    let np: usize = c.conversion.iter().map(|x| x.plates).sum();
    // differences of magnitudes: + means the grillage gives more (also for M−)
    let three = |v: [f64; 3]| vec![fmt(v[0]), fmt(v[1]), fmt(v[2]), pct(v[2].abs(), v[0].abs()), pct(v[2].abs(), v[1].abs())];
    let row = |label: &str, cells: Vec<String>| {
        let mut r = vec![label.to_string()];
        r.extend(cells);
        r
    };
    let tot = |k: usize| c.totals[k].iter().sum::<f64>();
    out.push(Table {
        id: "fem_summary".into(),
        title: tr("Slab models compared: summary (service D + L)").into(),
        headers: h(&["Quantity", "Grillage (file)", "Grillage (Hambly)", "FEM", "file vs FEM", "Hambly vs FEM"]),
        rows: vec![
            row(tr("Equations"), vec![c.equations[0].to_string(), c.equations[1].to_string(), c.equations[2].to_string(), String::new(), String::new()]),
            row(tr("Calculation time (s)"), vec![format!("{:.2}", c.seconds[0]), format!("{:.2}", c.seconds[1]), format!("{:.2}", c.seconds[2]), String::new(), String::new()]),
            row(tr("Total load D + L"), three([tot(0), tot(1), tot(2)])),
            row(tr("Largest vertical displacement"), three(c.max_dy)),
            row(tr("FEM mesh: shortest side / worst aspect ratio"), vec![String::new(), String::new(), format!("{} / {:.1}", fmt(c.min_side), c.worst_aspect), String::new(), String::new()]),
            row(tr("FEM mesh: nodes moved onto mesh lines (largest move)"), vec![String::new(), String::new(), format!("{} ({})", c.conversion.first().map_or(0, |r| r.snapped), fmt(c.conversion.first().map_or(0.0, |r| r.snap_max))), String::new(), String::new()]),
            row(tr("Largest difference of a support reaction"), vec![String::new(), String::new(), String::new(), format!("{:.1}%", 100.0 * c.reaction_diff[0]), format!("{:.1}%", 100.0 * c.reaction_diff[1])]),
        ],
        note: Some(tf("FEM: {0} shell elements ({1} of them triangles) on a rectangular mesh of each floor (slabs that are skewed, inclined or vertical: in their own plane, triangles only along a skewed side), sharing the grillage lines and those of beams and columns; the slab bars are removed, beams are split at the mesh nodes. Hambly: the same grillage with I = b t³/12 and J = b t³/6 per strip of width b and no hinges at the edges, like the plates. Differences: size of the grillage value relative to FEM (+: the grillage gives more, for negative moments too).", &[&np, &tri])),
    });
    let mut slab_rows = Vec::new();
    for s in &c.slabs {
        slab_rows.push(row(&format!("{} δ", s.name), three(s.deflection)));
        for (d, n) in [(0, "x"), (1, "z")] {
            slab_rows.push(row(&format!("{} M{n}+", s.name), three(s.m_pos[d])));
            slab_rows.push(row(&format!("{} M{n}−", s.name), three(s.m_neg[d])));
        }
    }
    out.push(Table {
        id: "fem_slabs".into(),
        title: tr("Slabs: deflection and moments per unit width (service D + L)").into(),
        headers: h(&["Slab", "Grillage (file)", "Grillage (Hambly)", "FEM", "file vs FEM", "Hambly vs FEM"]),
        rows: slab_rows,
        note: Some(tr("δ: largest deflection relative to the slab's corners. M+: largest in the middle three fifths; M−: most negative in the first and last fifth. FEM moments at element centres, turned to the slab's directions.").into()),
    });
    let mut beam_rows = Vec::new();
    for x in &c.beams {
        beam_rows.push(row(&format!("{} M+", x.name), three(x.m_pos)));
        beam_rows.push(row(&format!("{} M−", x.name), three(x.m_neg)));
        beam_rows.push(row(&format!("{} δ", x.name), three(x.deflection)));
    }
    out.push(Table {
        id: "fem_beams".into(),
        title: tr("Beams: moments and deflection (service D + L)").into(),
        headers: h(&["Beam", "Grillage (file)", "Grillage (Hambly)", "FEM", "file vs FEM", "Hambly vs FEM"]),
        rows: beam_rows,
        note: Some(tr("Whole beam (all its spans); δ: largest displacement of its nodes relative to the line between its ends.").into()),
    });
    out
}
