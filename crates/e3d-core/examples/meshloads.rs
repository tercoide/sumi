//! Debug: vertical load per state and per slab region before / after the own mesh.
use e3d_core::*;
use std::collections::BTreeMap;

fn totals(m: &Model) -> BTreeMap<i32, f64> {
    let mut t = BTreeMap::new();
    for n in &m.nodes {
        for l in &n.loads {
            *t.entry(l.state).or_insert(0.0) += l.fy;
        }
    }
    let ends = m.bar_ends_xyz();
    for (b, e) in m.bars.iter().zip(&ends) {
        let Some((pa, pb)) = e else { continue };
        for c in &b.loads {
            if let Some((f, _)) = e3d_core::fem::bar_load_resultant(*pa, *pb, c) {
                *t.entry(c.state).or_insert(0.0) += f[1];
            }
        }
    }
    t
}

fn main() {
    let f = std::env::args().nth(1).unwrap();
    let lib = MaterialLibrary::builtin();
    let l = ce5::read_file_with(std::path::Path::new(&f), &lib, ce5::ReadMode::Fixed).unwrap();
    let m = l.model;
    let (g, _) = m.with_slab_model(fem::SlabModel::Fem);
    areas(&m, &g);
    cmp_loads(&m);
    grillage_area(&m);
    hanging(&g);
    let (a, b) = (totals(&m), totals(&g));
    for (s, v) in &a {
        println!("state {s}: before {v:.1} after {:.1} diff {:.1}", b.get(s).unwrap_or(&0.0), b.get(s).unwrap_or(&0.0) - v);
    }
}

#[allow(dead_code)]
fn areas(m: &Model, g: &Model) {
    for (si, s) in m.slabs.iter().enumerate() {
        let a = m.slab_area(s).unwrap_or(0.0);
        let pa: f64 = g.plates.iter().enumerate().filter(|(_, p)| p.slab == s.handle).map(|(i, _)| e3d_core::fem::plate_area(g, i)).sum();
        if (pa - a).abs() > 1e-3 * a.max(1.0) {
            println!("slab #{} area {a:.3} plates {pa:.3}", si + 1);
        }
    }
}

#[allow(dead_code)]
fn cmp_loads(m: &Model) {
    let lib = MaterialLibrary::builtin();
    let f = units::UnitFactors::from_units(&m.units);
    let mut a = m.clone();
    a.plates.clear();
    let ta = a.comparison_loads(&lib, &f, [1, 2, 3]);
    let mut b = a.clone();
    b.mesh_slabs();
    let tb = b.comparison_loads(&lib, &f, [1, 2, 3]);
    println!("grillage {ta:?}\nfem      {tb:?}");
    let ia: std::collections::HashSet<usize> = a.slab_members(false).iter().flatten().copied().collect();
    let ib: std::collections::HashSet<usize> = b.slab_members(false).iter().flatten().copied().collect();
    println!("bars {} / {}, in slabs {} / {}", a.bars.len(), b.bars.len(), ia.len(), ib.len());
}

#[allow(dead_code)]
fn grillage_area(m: &Model) {
    let members = m.slab_members(false);
    let ends = m.bar_ends_xyz();
    let mut miss = 0.0;
    for (si, s) in m.slabs.iter().enumerate() {
        if members[si].is_empty() { continue; }
        let frame = m.bars_in_slab(si, &members[si], &ends);
        let w = m.tributary_widths(&frame, m.slab_normal(si));
        let got: f64 = frame.iter().zip(&w).map(|(&b, &w)| { let (a, c) = ends[b].unwrap(); w * ((c[0]-a[0]).powi(2)+(c[1]-a[1]).powi(2)+(c[2]-a[2]).powi(2)).sqrt() }).sum();
        let a = m.slab_area(s).unwrap_or(0.0);
        if (got - a).abs() > 1e-3 * a {
            miss += a - got;
            println!("slab #{} area {a:.3} grillage {got:.3}", si + 1);
        }
    }
    println!("missing {miss:.3}");
}

#[allow(dead_code)]
fn hanging(g: &Model) {
    use std::collections::HashMap;
    let idx: HashMap<&str, usize> = g.nodes.iter().enumerate().map(|(i, n)| (n.handle.as_str(), i)).collect();
    let p = |i: usize| [g.nodes[i].x, g.nodes[i].y, g.nodes[i].z];
    let mut count: HashMap<(usize, usize), usize> = HashMap::new();
    let mut pn = std::collections::HashSet::new();
    for pl in &g.plates {
        for e in 0..4 {
            let (a, b) = (idx[pl.nodes[e].as_str()], idx[pl.nodes[(e + 1) % 4].as_str()]);
            pn.insert(a);
            if a != b { *count.entry((a.min(b), a.max(b))).or_default() += 1; }
        }
    }
    let cell = |q: [f64; 3]| ((q[0] / 0.5).floor() as i64, (q[1] / 0.5).floor() as i64, (q[2] / 0.5).floor() as i64);
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for &i in &pn { grid.entry(cell(p(i))).or_default().push(i); }
    let mut bad = 0;
    for (&(a, b), &c) in &count {
        if c != 1 { continue; }
        let (pa, pb) = (p(a), p(b));
        let d = [pb[0]-pa[0], pb[1]-pa[1], pb[2]-pa[2]];
        let l2 = d[0]*d[0]+d[1]*d[1]+d[2]*d[2];
        let steps = (l2.sqrt() / 0.25).ceil() as usize + 1;
        let mut seen = std::collections::HashSet::new();
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let q = [pa[0]+d[0]*t, pa[1]+d[1]*t, pa[2]+d[2]*t];
            let c0 = cell(q);
            for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
                for &i in grid.get(&(c0.0+dx, c0.1+dy, c0.2+dz)).map(|v| v.as_slice()).unwrap_or(&[]) {
                    if i == a || i == b || !seen.insert(i) { continue; }
                    let v = p(i);
                    let w = [v[0]-pa[0], v[1]-pa[1], v[2]-pa[2]];
                    let t = (w[0]*d[0]+w[1]*d[1]+w[2]*d[2]) / l2;
                    let off = [w[0]-t*d[0], w[1]-t*d[1], w[2]-t*d[2]];
                    if t > 1e-6 && t < 1.0-1e-6 && (off[0]*off[0]+off[1]*off[1]+off[2]*off[2]).sqrt() < 1e-3 {
                        bad += 1;
                        if bad <= 8 { println!("hanging node {} on edge {} {}: {:?}", g.nodes[i].handle, g.nodes[a].handle, g.nodes[b].handle, v); }
                    }
                }
            }}}
        }
    }
    println!("hanging nodes: {bad}");
}
