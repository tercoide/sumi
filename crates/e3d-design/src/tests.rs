use super::*;
use e3d_core::{edit::SlabSpec, Beam, BarLoad, Support};

fn pinned() -> Support {
    Support { ry: 1, rz: 1, rmx: 1, ..Default::default() }
}

/// Two equal spans L = 4 m, 0.20 x 0.40 m, H21, dead load 3000 kg/m.
fn two_spans() -> Model {
    let mut m = Model { structure_type: 4, ..Model::default() };
    let a = m.add_node(0.0, 3.0, 0.0);
    let b = m.add_node(4.0, 3.0, 0.0);
    let c = m.add_node(8.0, 3.0, 0.0);
    m.nodes[0].support = Some(Support { rx: 1, ..pinned() });
    m.nodes[1].support = Some(pinned());
    m.nodes[2].support = Some(pinned());
    let s = m.rect_section(0.2, 0.4);
    // the second bar runs backwards: signs must not depend on it
    m.add_bar(&a, &b, "Hormigon_H21", Some(s)).unwrap();
    m.add_bar(&c, &b, "Hormigon_H21", Some(s)).unwrap();
    for bar in &mut m.bars {
        bar.kind = KIND_BEAM;
        bar.loads.push(BarLoad { kind: 22, py: -3000.0, state: 1, ..Default::default() });
    }
    m.beams.push(Beam { name: "V1".into(), number: 1, node1: a, node2: c, section: Some(s), ..Default::default() });
    m
}

#[test]
fn continuous_beam_textbook_values() {
    let m = two_spans();
    let d = run(&m, &MaterialLibrary::builtin(), &Options::default(), &Settings::default()).unwrap();
    assert_eq!(d.combos.iter().filter(|c| c.kind == ComboKind::Ultimate).count(), 1, "{:?}", d.combos); // 1.4 D
    assert_eq!(d.beams.len(), 2, "split at the middle support");
    let q = 1.4 * 3000.0;
    let (l, s1, s2) = (4.0, &d.beams[0], &d.beams[1]);
    assert!((s1.m_neg_f + q * l * l / 8.0).abs() < 1e-6 * q, "{}", s1.m_neg_f);
    assert!((s2.m_neg_i + q * l * l / 8.0).abs() < 1e-6 * q, "{}", s2.m_neg_i);
    assert!(s1.m_neg_i.abs() < 1e-6 && s2.m_neg_f.abs() < 1e-6);
    // 9/128 q L² at 3L/8, sampled every L/25
    let mpos = 9.0 / 128.0 * q * l * l;
    assert!((s1.m_pos - mpos).abs() < 0.005 * mpos, "{} vs {mpos}", s1.m_pos);
    assert!((s2.m_pos - mpos).abs() < 0.005 * mpos);
    // shear: 3/8 qL at the end, 5/8 qL at the middle support
    assert!((s1.v_i - 0.375 * q * l).abs() < 1e-6 * q && (s1.v_f - 0.625 * q * l).abs() < 1e-6 * q);
    // deflection qL⁴/185EI at 0.4215 L (service D)
    let e = 270_000.0 * 1e4; // kilo/cm2 -> kilo/m2
    let i = 0.2 * 0.4f64.powi(3) / 12.0;
    let delta = 3000.0 * l.powi(4) / (185.0 * e * i);
    let got = s1.deflection.unwrap();
    assert!((got - delta).abs() < 0.01 * delta, "{got} vs {delta}");
    // steel: bottom positive, top at the middle support
    assert!(s1.bottom.as_req > 0.0 && s1.top_f.as_req > s1.bottom.as_req);
    assert_eq!(s1.top_i.as_req, 0.0);
    assert!(!tables(&d, &m).is_empty());
}

#[test]
fn chains_without_lbeams() {
    let mut m = two_spans();
    m.beams.clear();
    let d = run(&m, &MaterialLibrary::builtin(), &Options::default(), &Settings::default()).unwrap();
    assert_eq!(d.beams.len(), 2);
    assert_eq!(d.beams[0].beam, "V1");
    assert!(d.beams[0].m_neg_f < 0.0 || d.beams[0].m_neg_i < 0.0);
}

#[test]
fn combinations_with_wind() {
    let mut m = two_spans();
    m.state_names[2] = "Accidental".into();
    m.state_names[3] = "Viento izq".into();
    m.bars[0].loads.push(BarLoad { kind: 22, py: -500.0, state: 3, ..Default::default() });
    m.nodes[1].loads.push(e3d_core::NodeLoad { fx: 100.0, state: 4, ..Default::default() });
    let (c, notes) = default_combos(&m);
    let names: Vec<&str> = c.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"1,2 D + 1,6 L") && names.contains(&"0,9 D − 1,6 W4"), "{names:?}");
    assert_eq!(c.iter().filter(|c| c.kind == ComboKind::Service).count(), 1);
    assert_eq!(notes.len(), 3);
}

#[test]
fn square_slab_is_symmetric() {
    let mut m = Model { structure_type: 4, ..Model::default() };
    m.add_slab(&SlabSpec {
        corners: [[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 4.0], [0.0, 3.0, 4.0]],
        spacing: 0.5,
        thickness: 0.12,
        material: "Hormigon_H21".into(),
        lightening: 1.0,
        g: 300.0,
        g_state: 1,
        p: 200.0,
        p_state: 3,
    });
    // simply supported along the four edges
    for n in &mut m.nodes {
        let edge = n.x.abs() < 1e-9 || (n.x - 4.0).abs() < 1e-9 || n.z.abs() < 1e-9 || (n.z - 4.0).abs() < 1e-9;
        if edge {
            n.support = Some(Support { rx: 1, ry: 1, rz: 1, ..Default::default() });
        }
    }
    let d = run(&m, &MaterialLibrary::builtin(), &Options::default(), &Settings::default()).unwrap();
    let s = &d.slabs[0];
    assert!(s.x.m_pos > 0.0 && (s.x.m_pos - s.z.m_pos).abs() < 1e-6 * s.x.m_pos, "{:?} {:?}", s.x, s.z);
    // simply supported square plate, ν = 0: m = 0.0479 q a² (Timoshenko, table 8: 0.0479 for ν = 0.3 at the centre);
    // the grillage has no twisting stiffness of a plate, so it is larger, up to q a²/8 / 2 per direction
    let q = 1.2 * 300.0 + 1.6 * 200.0;
    assert!(s.x.m_pos > 0.03 * q * 16.0 && s.x.m_pos < 0.0625 * q * 16.0 * 1.05, "{}", s.x.m_pos);
    assert!(s.deflection.unwrap() > 0.0);
    assert!(s.x.bottom.as_req >= 0.0018 * 1000.0 * 120.0 - 1e-9);
}

#[test]
fn wood_armer_cases() {
    // pure twist: steel both ways, top and bottom
    assert_eq!(wood_armer(0.0, 0.0, 2.0, 1.0), (2.0, 2.0));
    assert_eq!(wood_armer(0.0, 0.0, 2.0, -1.0), (-2.0, -2.0));
    // no twist: the moments themselves
    assert_eq!(wood_armer(3.0, 1.0, 0.0, 1.0), (3.0, 1.0));
    assert_eq!(wood_armer(3.0, 1.0, 0.0, -1.0), (-0.0, -0.0));
    // mx + |mxy| < 0: no x steel, y gets my + mxy²/|mx|
    let (x, y) = wood_armer(-5.0, 4.0, 1.0, 1.0);
    assert_eq!(x, 0.0);
    assert!((y - (4.0 + 1.0 / 5.0)).abs() < 1e-12);
}

#[test]
fn square_slab_as_plates_is_designed() {
    let mut m = Model { structure_type: 4, ..Model::default() };
    m.add_slab(&SlabSpec {
        corners: [[0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 3.0, 4.0], [0.0, 3.0, 4.0]],
        spacing: 0.5,
        thickness: 0.12,
        material: "Hormigon_H21".into(),
        lightening: 1.0,
        g: 300.0,
        g_state: 1,
        p: 200.0,
        p_state: 3,
    });
    for n in &mut m.nodes {
        let edge = n.x.abs() < 1e-9 || (n.x - 4.0).abs() < 1e-9 || n.z.abs() < 1e-9 || (n.z - 4.0).abs() < 1e-9;
        if edge {
            n.support = Some(Support { rx: 1, ry: 1, rz: 1, ..Default::default() });
        }
    }
    let (fem, _) = m.with_slab_model(e3d_core::fem::SlabModel::Fem);
    let d = run(&fem, &MaterialLibrary::builtin(), &Options::default(), &Settings::default()).unwrap();
    let s = &d.slabs[0];
    // simply supported square plate, q = 1.2·300 + 1.6·200 = 680: centre m = 0.0368 (1 + ν) q a² = 480 (ν = 0.2);
    // Wood–Armer adds |mxy| near the corners, so the design moment is at least that
    let q = 1.2 * 300.0 + 1.6 * 200.0;
    let m0 = 0.0368 * 1.2 * q * 16.0;
    assert!(s.x.m_pos > 0.98 * m0 && s.x.m_pos < 1.6 * m0, "{} vs {m0}", s.x.m_pos);
    assert!((s.x.m_pos - s.z.m_pos).abs() < 1e-6 * s.x.m_pos);
    assert!(s.x.bottom.as_req > 0.0 && s.deflection.unwrap() > 0.0);
}
