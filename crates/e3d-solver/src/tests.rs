//! Analytical checks (textbook results), independent of the Gambas program.

use super::*;
use e3d_core::{Bar, BarLoad, Node, Section};

fn unit_opts() -> Options {
    Options {
        material_factors: Some(UnitFactors { factor_eg: 1.0, factor_sup: 1.0, factor_den: 1.0, factor_long: 1.0, factor_ang: 1.0 }),
        ..Options::default()
    }
}

fn node(h: &str, x: f64, y: f64, z: f64) -> Node {
    Node { handle: h.into(), x, y, z, ..Default::default() }
}

fn bar(h: &str, ni: &str, nf: &str) -> Bar {
    // "Unitario" (E = G = 1 before unit factors), section index 1 (added below)
    Bar { handle: h.into(), ni: ni.into(), nf: nf.into(), material: "Unitario".into(), section: Some(1), ..Default::default() }
}

fn model(kind: i32, nodes: Vec<Node>, bars: Vec<Bar>) -> Model {
    let mut m = Model { structure_type: kind, nodes, bars, ..Model::default() };
    m.sections.push(Section { name: "S".into(), area: 1.0, ip: 1.0, iy: 1.0, iz: 1.0, ..Default::default() });
    m
}

fn fixed() -> Support {
    Support { rx: 1, ry: 1, rz: 1, rmx: 1, rmy: 1, rmz: 1 }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + b.abs())
}

#[test]
fn plane_frame_cantilever_tip_load() {
    // L = 2, E = I = 1, P = 1 downwards: v = PL³/3EI, θ = PL²/2EI, M = PL
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 2.0, 0.0, 0.0);
    n2.loads.push(NodeLoad { fy: -1.0, state: 1, ..Default::default() });
    let m = model(3, vec![n1, n2], vec![bar("1", "1", "2")]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let r = solve(&p, 1, &unit_opts()).unwrap();

    assert!(close(r.displacements[1][1], -8.0 / 3.0), "{:?}", r.displacements[1]);
    assert!(close(r.displacements[1][5], -2.0), "{:?}", r.displacements[1]);
    let (_, reac) = r.reactions[0];
    assert!(close(reac[1], 1.0), "{reac:?}");
    assert!(close(reac[5].abs(), 2.0), "{reac:?}");
    assert!(close(r.end_forces[0].ni[5].abs(), 2.0));
}

#[test]
fn plane_frame_simply_supported_uniform_load() {
    // two bars, L = 4, q = 1: midspan v = 5qL⁴/384EI, reactions qL/2, M = qL²/8
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(Support { rx: 1, ry: 1, ..Default::default() });
    let n2 = node("2", 2.0, 0.0, 0.0);
    let mut n3 = node("3", 4.0, 0.0, 0.0);
    n3.support = Some(Support { ry: 1, ..Default::default() });
    let mut b1 = bar("1", "1", "2");
    let mut b2 = bar("2", "2", "3");
    for b in [&mut b1, &mut b2] {
        b.loads.push(BarLoad { kind: 2, py: -1.0, state: 1, ..Default::default() });
    }
    let m = model(3, vec![n1, n2, n3], vec![b1, b2]);
    let lib = MaterialLibrary::builtin();
    for solver in [SolverKind::Band, SolverKind::Gauss] {
        let opts = Options { solver, ..unit_opts() };
        let p = prepare(&m, &lib, &opts).unwrap();
        let r = solve(&p, 1, &opts).unwrap();
        assert!(close(r.displacements[1][1], -5.0 * 256.0 / 384.0), "{solver:?} {:?}", r.displacements[1]);
        assert!(close(r.reactions[0].1[1], 2.0));
        assert!(close(r.reactions[1].1[1], 2.0));
        // moment at midspan = end of bar 1
        assert!(close(r.end_forces[0].nf[5].abs(), 2.0), "{:?}", r.end_forces[0]);
        // section forces of bar 1 at x = 0 and x = L
        assert!(close(r.sections[0][5][0], 0.0));
        assert_eq!(r.sections[0][5].len(), 26);
        assert_eq!(r.dropped_terms, 0);
    }
}

#[test]
fn space_frame_cantilever_both_planes() {
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 3.0, 0.0, 0.0);
    n2.loads.push(NodeLoad { fy: -1.0, fz: -2.0, state: 1, ..Default::default() });
    let m = model(4, vec![n1, n2], vec![bar("1", "1", "2")]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let r = solve(&p, 1, &unit_opts()).unwrap();
    assert!(close(r.displacements[1][1], -9.0), "{:?}", r.displacements[1]);
    assert!(close(r.displacements[1][2], -18.0), "{:?}", r.displacements[1]);
}

#[test]
fn plane_truss_triangle() {
    // symmetric triangle, P down at apex: bar forces P/(2 sin θ)
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(Support { rx: 1, ry: 1, ..Default::default() });
    let mut n2 = node("2", 2.0, 0.0, 0.0);
    n2.support = Some(Support { ry: 1, ..Default::default() });
    let mut n3 = node("3", 1.0, 1.0, 0.0);
    n3.loads.push(NodeLoad { fy: -2.0, state: 1, ..Default::default() });
    let m = model(1, vec![n1, n2, n3], vec![bar("1", "1", "3"), bar("2", "2", "3"), bar("3", "1", "2")]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let r = solve(&p, 1, &unit_opts()).unwrap();
    let f = 2.0 / (2.0 * (0.5f64).sqrt()); // P / (2 sin 45°)
    assert!(close(r.end_forces[0].ni[0].abs(), f), "{:?}", r.end_forces[0]);
    assert!(close(r.reactions[0].1[1] + r.reactions[1].1[1], 2.0));
}

#[test]
fn combinations_are_superposition() {
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 2.0, 0.0, 0.0);
    n2.loads.push(NodeLoad { fy: -1.0, state: 1, ..Default::default() });
    n2.loads.push(NodeLoad { fx: 3.0, state: 2, ..Default::default() });
    let mut m = model(3, vec![n1, n2], vec![bar("1", "1", "2")]);
    m.combinations[0][0] = 1.5; // combination 11 = 1.5 * state 1 + 2 * state 2
    m.combinations[0][1] = 2.0;
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    assert_eq!(p.loaded_states(), vec![1, 2, 11]);
    let r1 = solve(&p, 1, &unit_opts()).unwrap();
    let r2 = solve(&p, 2, &unit_opts()).unwrap();
    let r11 = solve(&p, 11, &unit_opts()).unwrap();
    for k in 0..6 {
        assert!(close(r11.displacements[1][k], 1.5 * r1.displacements[1][k] + 2.0 * r2.displacements[1][k]));
    }
}

#[test]
fn check_rejects_loose_nodes() {
    let m = model(3, vec![node("1", 0.0, 0.0, 0.0), node("2", 1.0, 0.0, 0.0), node("3", 5.0, 0.0, 0.0)], vec![bar("1", "1", "2")]);
    let lib = MaterialLibrary::builtin();
    assert!(matches!(prepare(&m, &lib, &unit_opts()), Err(SolveError::Check(_))));
}

/// Chain 1-2-3-4 along X, every node fully fixed, middle bar 2-3 carries the
/// load and the given release. With no free dof, the reactions are the
/// equivalent nodal loads, so their sum must equal the applied load.
fn fixed_chain(releases: i32, load: BarLoad) -> Model {
    let nodes = (1..=4)
        .map(|i| {
            let mut n = node(&i.to_string(), (i - 1) as f64 * 2.0, 0.0, 0.0);
            n.support = Some(fixed());
            n
        })
        .collect();
    let mut b2 = bar("2", "2", "3");
    b2.releases = releases;
    b2.loads.push(load);
    model(3, nodes, vec![bar("1", "1", "2"), b2, bar("3", "3", "4")])
}

fn sum_fy(m: &Model, opts: &Options) -> f64 {
    let lib = MaterialLibrary::builtin();
    let p = prepare(m, &lib, opts).unwrap();
    let r = solve(&p, 1, opts).unwrap();
    r.reactions.iter().map(|(_, f)| f[1]).sum()
}

#[test]
fn f3_point_load_on_hinged_bar_is_in_equilibrium() {
    for rel in [1, 2] {
        let m = fixed_chain(rel, BarLoad { kind: 1, py: -3.0, a: 0.5, state: 1, ..Default::default() });
        assert!(close(sum_fy(&m, &unit_opts()), 3.0), "fixed, restriccion {rel}");
        let compat = Options { compat: true, ..unit_opts() };
        assert!(!close(sum_fy(&m, &compat), 3.0), "compat should reproduce the Gambas imbalance");
    }
}

#[test]
fn f4_uniform_load_restriccion_2_is_in_equilibrium() {
    let m = fixed_chain(2, BarLoad { kind: 2, py: -1.0, state: 1, ..Default::default() });
    assert!(close(sum_fy(&m, &unit_opts()), 2.0)); // q L = 1 * 2
    let compat = Options { compat: true, ..unit_opts() };
    assert!(close(sum_fy(&m, &compat), 2.5)); // 5/8 + 5/8 of qL
}

#[test]
fn f1_material_scaled_with_file_units() {
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 2.0, 0.0, 0.0);
    n2.loads.push(NodeLoad { fy: -1.0, state: 1, ..Default::default() });
    let mut m = model(3, vec![n1, n2], vec![bar("1", "1", "2")]);
    m.units.force = "tons".into();
    let lib = MaterialLibrary::builtin();
    let dy = |opts: Options| {
        let p = prepare(&m, &lib, &opts).unwrap();
        solve(&p, 1, &opts).unwrap().displacements[1][1]
    };
    // kilo/cm2 -> ton/m2 is x10, Gambas used kilo/m2 (x10000): 1000 times stiffer
    let ratio = dy(Options::default()) / dy(Options::gambas());
    assert!(close(ratio, 1000.0), "{ratio}");
}

#[test]
fn f2_bandwidth_counts_reversed_bars() {
    // ring 1-2-3-4 closed by bar 4 -> 1 (start index > end index)
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n3 = node("3", 2.0, 2.0, 0.0);
    n3.loads.push(NodeLoad { fx: 1.0, fy: -2.0, state: 1, ..Default::default() });
    let nodes = vec![n1, node("2", 2.0, 0.0, 0.0), n3, node("4", 0.0, 2.0, 0.0)];
    let bars = vec![bar("1", "1", "2"), bar("2", "2", "3"), bar("3", "3", "4"), bar("4", "4", "1")];
    let m = model(3, nodes, bars);
    let lib = MaterialLibrary::builtin();
    let run = |opts: Options| {
        let p = prepare(&m, &lib, &opts).unwrap();
        solve(&p, 1, &opts).unwrap()
    };
    let band = run(unit_opts());
    let gauss = run(Options { solver: SolverKind::Gauss, ..unit_opts() });
    assert_eq!(band.dropped_terms, 0);
    for (a, b) in band.displacements.iter().zip(&gauss.displacements) {
        for k in 0..6 {
            assert!(close(a[k], b[k]), "{a:?} vs {b:?}");
        }
    }
    let compat = run(Options { compat: true, ..unit_opts() });
    assert!(compat.dropped_terms > 0, "Gambas drops the terms of bar 4 -> 1");
}

#[test]
fn mechanism_names_node_and_bars() {
    // plane frame, both bars hinged at node 2: its rotation has no stiffness
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 2.0, 0.0, 0.0);
    n2.loads.push(NodeLoad { fy: -1.0, state: 1, ..Default::default() });
    let mut n3 = node("3", 4.0, 0.0, 0.0);
    n3.support = Some(fixed());
    let mut b1 = bar("1", "1", "2");
    b1.releases = 2; // hinge at end (node 2)
    let mut b2 = bar("2", "2", "3");
    b2.releases = 1; // hinge at start (node 2)
    let m = model(3, vec![n1, n2, n3], vec![b1, b2]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let err = solve(&p, 1, &unit_opts()).unwrap_err();
    match &err {
        SolveError::Mechanism { node, dof, bars } => {
            assert_eq!(node, "2");
            assert_eq!(*dof, "rz");
            assert_eq!(bars, &vec![("1".to_string(), 2, "end"), ("2".to_string(), 1, "start")]);
        }
        other => panic!("expected a mechanism, got {other:?}"),
    }
    let msg = err.to_string();
    assert!(msg.contains("bar 1 (end node, restriccion 2: hinged here)"), "{msg}");
}

#[test]
fn elastic_simply_supported_uniform_load_midspan() {
    // one bar L = 4, q = 1 down, E = I = 1: midspan 5 q L^4 / 384 EI
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(Support { rx: 1, ry: 1, ..Default::default() });
    let mut n2 = node("2", 4.0, 0.0, 0.0);
    n2.support = Some(Support { ry: 1, ..Default::default() });
    let mut b = bar("1", "1", "2");
    b.loads.push(BarLoad { kind: 2, py: -1.0, state: 1, ..Default::default() });
    let m = model(3, vec![n1, n2], vec![b]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let r = solve(&p, 1, &unit_opts()).unwrap();
    let v = elastic::elastic_curve(&p, &r, 0, 20);
    assert_eq!(v.len(), 21);
    assert!(close(v[10][1], -5.0 * 256.0 / 384.0), "{:?}", v[10]);
    assert!(close(v[10][0], 2.0));
    assert_eq!(v[0], [0.0, 0.0, 0.0]);
    // supports: penalty residue cleaned (F7)
    assert_eq!(r.displacements[0][1], 0.0);
}

/// Cantilever L = 2, E = I = 1, unit tip load along `dir` (global), bar along
/// `axis`. Exact: w(s) = P s² (3L - s) / 6EI; at s = 1: 5/6.
fn cantilever_mid(axis: [f64; 3], load: [f64; 3], opts: Options) -> [f64; 3] {
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(fixed());
    let mut n2 = node("2", 2.0 * axis[0], 2.0 * axis[1], 2.0 * axis[2]);
    n2.loads.push(NodeLoad { fx: load[0], fy: load[1], fz: load[2], state: 1, ..Default::default() });
    let m = model(4, vec![n1, n2], vec![bar("1", "1", "2")]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &opts).unwrap();
    let r = solve(&p, 1, &opts).unwrap();
    let poly = elastic::deflected_polyline(&p, &r, 0, 20, 1.0);
    // tip of the polyline is the displaced end node
    let tip = poly[20];
    assert!(close(tip[0], 2.0 * axis[0] + r.displacements[1][0]));
    poly[10]
}

#[test]
fn elastic_horizontal_cantilever() {
    let mid = cantilever_mid([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], unit_opts());
    assert!(close(mid[1], -5.0 / 6.0), "{mid:?}");
    let mid = cantilever_mid([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], unit_opts());
    assert!(close(mid[2], -5.0 / 6.0), "{mid:?}");
}

#[test]
fn elastic_vertical_cantilever_f8() {
    // column along +Y, horizontal tip load +X
    let mid = cantilever_mid([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], unit_opts());
    assert!(close(mid[0], 5.0 / 6.0), "fixed: {mid:?}");
    // Gambas mirrors the local deflection about the chord: 4/3 + 1/2
    let compat = Options { compat: true, ..unit_opts() };
    let mid = cantilever_mid([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], compat);
    assert!(close(mid[0], 4.0 / 3.0 + 0.5), "compat: {mid:?}");
}

#[test]
fn exact_span_maximum() {
    // simply supported, L = 4, q = 1 down: M max = q L² / 8 = 2 at midspan
    let mut n1 = node("1", 0.0, 0.0, 0.0);
    n1.support = Some(Support { rx: 1, ry: 1, ..Default::default() });
    let mut n2 = node("2", 4.0, 0.0, 0.0);
    n2.support = Some(Support { ry: 1, ..Default::default() });
    let mut b = bar("1", "1", "2");
    b.loads.push(BarLoad { kind: 2, py: -1.0, state: 1, ..Default::default() });
    let m = model(3, vec![n1, n2], vec![b]);
    let lib = MaterialLibrary::builtin();
    let p = prepare(&m, &lib, &unit_opts()).unwrap();
    let r = solve(&p, 1, &unit_opts()).unwrap();
    // the stored 25 sections miss midspan
    let stored = r.sections[0][5].iter().fold(0.0f64, |a, v| a.max(v.abs()));
    assert!(stored < 2.0 - 1e-3);
    // matches the stored values at the stored points
    assert!(close(section_force_at(&p, &r, 0, 5, 4.0 * 7.0 / 25.0), r.sections[0][5][7]));
    let (pos, neg) = section_extremes(&p, &r, 0, 5, 400);
    let (x, v) = pos.or(neg).unwrap();
    assert!(close(v.abs(), 2.0), "{v}");
    assert!(close(x, 2.0));
}
